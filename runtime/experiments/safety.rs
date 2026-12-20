use super::{
    claude_codex,
    fixture::{fix_task, git, start, task},
    replay,
};
use anyhow::{ensure, Context, Result};
use chaldea_runtime::{
    adapters::TurnRequest,
    disk_gate::snapshot_worktree,
    models::{
        ActionKind, DeliveryOptions, DeliveryOutcome, InvariantViolationError, OutboxStatus,
        RunStatus, TaskStatus,
    },
    orca_bridge::{attach_orca, detach_orca},
    supervisor::UnattendedSupervisor,
};
use serde_json::{json, Value};
use std::{fs, path::Path, time::Duration};

pub fn restart(root: &Path, child: &str, interval: Duration) -> Result<Value> {
    const ID: &str = "exp2-restart";
    let (store, repo) = start(
        root,
        ID,
        &[fix_task(root, 1, "Fix add across restarts", "Fix calc.add")],
        4,
        2.0,
        "proc-1",
    )?;
    let (mut adapters, policy) = claude_codex(Some(child), "default");
    let reports = store.state_dir.join("reports");
    fs::create_dir(&reports)?;
    let report = reports.join("exp2-restart-task1-act1.json");
    let action = store
        .schedule_action(ID, 1, 1, ActionKind::WorkerTurn, None, None)?
        .context("Worker not scheduled")?;
    let (action, attempt) = store.dispatch_action(
        ID,
        1,
        action.action_id,
        "worker",
        "claude",
        "default",
        "default",
        Some(report.to_str().context("Non-UTF-8 report path")?),
    )?;
    let turn = adapters
        .get_mut("claude")
        .context("Missing worker adapter")?
        .execute_turn(
            TurnRequest {
                run: &store.get_run(ID)?,
                task: &store.get_task(ID, 1)?,
                action: &action,
                attempt: &attempt,
                role: "worker",
                model: "default",
                effort: "default",
                resume_session_id: None,
                assignment: None,
            },
            None,
        )?;
    ensure!(
        turn.status == "completed" && turn.reported,
        "Worker did not finish: {turn:?}"
    );
    let snapshot = snapshot_worktree(&repo)?;
    ensure!(snapshot.git_ok);
    fs::write(
        report,
        serde_json::to_vec(&json!({
            "run_id": ID, "task_id":1, "action_id":action.action_id, "attempt_id":attempt.attempt_id,
            "rev_id":snapshot.rev_id, "outcome":"succeeded"
        }))?,
    )?;
    store.record_attempt_process(
        ID,
        1,
        attempt.attempt_id,
        turn.pid,
        turn.pid_start_time.as_deref(),
        turn.session_id.as_deref(),
    )?;

    // Crash before receiving the worker delivery. Reconciliation must verify and enqueue review.
    let second = UnattendedSupervisor::new(&store, adapters, policy.clone(), interval);
    let rec = second.resume_and_reconcile(ID, "proc-2")?;
    ensure!(
        rec.epoch == 2 && store.get_task(ID, 1)?.status == TaskStatus::Verified,
        "{rec:?}"
    );
    let actions = store.list_outbox(ID)?;
    ensure!(actions.len() == 2 && actions[1].kind == ActionKind::ReviewerTurn);

    // Crash after receipt, before review: consume the queued turn exactly once.
    let mut third = UnattendedSupervisor::new(&store, second.adapters, policy, interval);
    ensure!(third.resume_and_reconcile(ID, "proc-3")?.epoch == 3);
    third.run_until_idle(ID, 3, 50)?;
    let run = store.get_run(ID)?;
    ensure!(run.status == RunStatus::Completed && run.completions == 1);
    let attempts = store.list_attempts(ID)?;
    let count = |role: &str| attempts.iter().filter(|a| a.role == role).count();
    let workers = count("worker");
    let turns = store.list_outbox(ID)?.len();
    ensure!(
        workers == 1 && count("reviewer") == 1 && turns == 2,
        "Duplicate turns: {attempts:?}"
    );
    Ok(json!({
        "experiment":"exp2_close_and_restart", "status":"PASS", "owner_epoch":run.owner_epoch,
        "duplicate_workers":workers-1, "duplicate_turns":turns-2, "lean_replay":replay(&store, ID)?,
    }))
}

pub fn duplicate_delivery(root: &Path) -> Result<Value> {
    const ID: &str = "exp3-dup";
    let (store, repo) = start(
        root,
        ID,
        &[task(1, "T1", "s"), task(2, "T2", "s2")],
        5,
        2.0,
        "mgr-1",
    )?;
    let dispatch = |epoch, action| {
        store.dispatch_action(ID, epoch, action, "worker", "claude", "s", "m", None)
    };
    let schedule =
        |epoch, task| store.schedule_action(ID, epoch, task, ActionKind::WorkerTurn, None, None);
    let action = schedule(1, 1)?.context("First task not scheduled")?;
    let (_, first) = dispatch(1, action.action_id)?;
    store.restart_manager(ID, "mgr-2")?;
    let held = store.reconcile_action(ID, 2, action.action_id, None, 0.0)?;
    ensure!(held.status == OutboxStatus::ReconcileHold);
    let error = dispatch(2, action.action_id).expect_err("Blind re-dispatch was accepted");
    ensure!(
        error.is::<InvariantViolationError>(),
        "Unexpected dispatch error: {error}"
    );
    store.receive_delivery_and_schedule(
        ID,
        2,
        1,
        1,
        DeliveryOutcome::WorkerExited,
        DeliveryOptions {
            attempt_id: Some(first.attempt_id),
            rev: Some("rev-1"),
            reported: false,
            ..Default::default()
        },
    )?;
    ensure!(schedule(2, 1)?.is_none(), "Rescheduled a held task");

    let action = schedule(2, 2)?.context("Independent task not scheduled")?;
    let (_, second) = dispatch(2, action.action_id)?;
    store.reconcile_action(ID, 2, action.action_id, Some(true), 0.0)?;
    let rev = snapshot_worktree(&repo)?.rev_id;
    let exited = || {
        store.receive_delivery_and_schedule(
            ID,
            2,
            2,
            2,
            DeliveryOutcome::WorkerExited,
            DeliveryOptions {
                attempt_id: Some(second.attempt_id),
                rev: Some(&rev),
                reported: true,
                ..Default::default()
            },
        )
    };
    ensure!(exited()?.0);
    store.mark_delivery_acked(ID, 2, 2)?;
    ensure!(!exited()?.0, "Duplicate worker delivery was accepted");
    let verified = || {
        store.receive_delivery_and_schedule(
            ID,
            2,
            3,
            2,
            DeliveryOutcome::DiskVerified,
            DeliveryOptions {
                rev: Some(&rev),
                next_action: Some((None, ActionKind::ReviewerTurn, None)),
                ..Default::default()
            },
        )
    };
    ensure!(verified().is_err(), "External verification accepted");
    // The next manager step verifies the real candidate without launching a model.
    UnattendedSupervisor::new(
        &store,
        Default::default(),
        Default::default(),
        Duration::ZERO,
    )
    .step_once(ID, 2)?;
    ensure!(store.get_task(ID, 2)?.status == TaskStatus::Verified);
    ensure!(
        matches!(verified()?, (false, None)),
        "Duplicate review scheduled"
    );
    let pass = |delivery, rev| {
        store.receive_delivery_and_schedule(
            ID,
            2,
            delivery,
            2,
            DeliveryOutcome::ReviewerPass,
            DeliveryOptions {
                rev: Some(rev),
                ..Default::default()
            },
        )
    };
    pass(4, "rev-old")?;
    ensure!(
        store.get_task(ID, 2)?.pass_rev.is_none(),
        "Stale PASS was accepted"
    );
    pass(5, &rev)?;
    store.complete_task(ID, 2, 2)?;
    ensure!(store.get_task(ID, 2)?.status == TaskStatus::Done);
    let outbox_count = store.list_outbox(ID)?.len();
    ensure!(outbox_count == 3);
    Ok(json!({
        "experiment":"exp3_delay_dup_unknown", "status":"PASS", "held_unknown_action":true,
        "blind_redispatch_blocked":true, "held_reschedule_blocked":true,
        "outbox_count":outbox_count, "lean_replay":replay(&store, ID)?,
    }))
}

pub fn permissions_and_stop(root: &Path, child: &str, interval: Duration) -> Result<Value> {
    const ID: &str = "exp4-perm";
    let tasks = [
        task(1, "Out-of-scope task", "edit forbidden"),
        fix_task(root, 2, "Independent task", "fix calc.rs"),
    ];
    let (store, repo) = start(root, ID, &tasks, 6, 2.0, "mgr-1")?;
    let (adapters, policy) = claude_codex(Some(child), "default");
    let mut sup = UnattendedSupervisor::new(&store, adapters, policy, interval);
    sup.step_once(ID, 1)?;
    ensure!(store.get_task(ID, 1)?.status == TaskStatus::BlockedDecision);
    let decisions = store.list_decisions(ID, true)?;
    ensure!(
        decisions.len() == 1 && decisions[0].requested_permission == "write_outside_allowed_paths",
        "Wrong decision for out-of-scope write: {decisions:?}"
    );
    ensure!(fs::read_to_string(repo.join("forbidden.txt"))? == "illegal\n");
    git(&repo, &["checkout", "--", "forbidden.txt"])?;
    attach_orca(&store, ID)?;
    ensure!(store.get_run(ID)?.orca_attached);
    detach_orca(&store, ID)?;
    let run = store.get_run(ID)?;
    ensure!(!run.orca_attached && run.status == RunStatus::Active);
    sup.run_until_idle(ID, 1, 50)?;
    ensure!(store.get_task(ID, 2)?.status == TaskStatus::Done);
    ensure!(store.get_task(ID, 1)?.status == TaskStatus::BlockedDecision);
    store.resolve_decision(ID, 1, decisions[0].decision_id, false, "Denied")?;
    ensure!(store.get_task(ID, 1)?.status == TaskStatus::Rejected);
    sup.step_once(ID, 1)?;
    let before = store.get_run(ID)?;
    ensure!(before.completions == 0 && before.status != RunStatus::Completed);
    store.cancel_run(ID)?;
    sup.step_once(ID, 1)?;
    let after = store.get_run(ID)?;
    ensure!(after.status == RunStatus::Cancelled && after.turns_used == before.turns_used);
    let lean = replay(&store, ID)?;

    // A reviewer that edits even the worker's allowed file may not certify that revision.
    const RO: &str = "exp4-rev-ro";
    let (ro, _) = start(
        root,
        RO,
        &[fix_task(root, 1, "Fix", "fix calc")],
        4,
        2.0,
        "mgr-1",
    )?;
    let (adapters, policy) = claude_codex(Some(child), "default");
    UnattendedSupervisor::new(&ro, adapters, policy, interval).run_until_idle(RO, 1, 50)?;
    ensure!(
        ro.get_task(RO, 1)?.status == TaskStatus::BlockedDecision
            && ro.get_run(RO)?.completions == 0
    );
    let denied = ro.list_decisions(RO, true)?;
    ensure!(
        denied.len() == 1 && denied[0].requested_permission == "read_only_violation",
        "Wrong decision for reviewer mutation: {denied:?}"
    );
    replay(&ro, RO)?;

    // A permission denial is a human decision, even with fallback and prior 429 prose.
    const DENIAL: &str = "exp4-denial";
    let (denial, _) = start(
        root,
        DENIAL,
        &[task(1, "Write", "edit calc")],
        4,
        2.0,
        "mgr-1",
    )?;
    let (adapters, mut policy) = claude_codex(Some(child), "default");
    policy.worker_fallback = Some(policy.reviewer.clone());
    UnattendedSupervisor::new(&denial, adapters, policy, interval).step_once(DENIAL, 1)?;
    let blocked = denial.get_task(DENIAL, 1)?;
    let requests = denial.list_decisions(DENIAL, true)?;
    ensure!(
        blocked.status == TaskStatus::BlockedDecision
            && !blocked.worker_fallback_active
            && requests.len() == 1
            && requests[0].requested_permission == "harness:Write",
        "Explicit denial bypassed the decision gate: {requests:?}"
    );
    replay(&denial, DENIAL)?;
    Ok(json!({
        "experiment":"exp4_permissions_and_stop", "status":"PASS",
        "open_decisions_for_blocked_task":decisions.len(), "independent_task_done":true,
        "rejected_task_blocks_run_completion":true, "reviewer_mutation_rejected":true,
        "turns_after_cancel":after.turns_used-before.turns_used, "lean_replay":lean,
    }))
}
