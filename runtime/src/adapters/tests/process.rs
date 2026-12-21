use super::super::*;
use crate::models::{ActionKind, OutboxStatus, RunStatus, StaleEpochError, TaskStatus};
use crate::process_fence::get_process_start_marker;
use serde_json::json;
use std::{env, fs, process::Command};
use tempfile::tempdir;

fn task() -> TaskRecord {
    TaskRecord {
        run_id: "r-agy".into(),
        task_id: 1,
        title: "Fix calc".into(),
        spec: "Fix add".into(),
        allowed_paths: vec!["calc.rs".into()],
        dod_commands: vec![vec!["cargo".into(), "test".into()]],
        depends_on: vec![],
        status: TaskStatus::Verified,
        review_round: 0,
        consecutive_failures: 0,
        last_failure_sig: None,
        reported_rev: Some("abc123".into()),
        verified_rev: Some("abc123".into()),
        pass_rev: None,
        worker_fallback_active: false,
        reviewer_fallback_active: false,
        pre_block_status: None,
    }
}

#[test]
fn reviewer_prompt_matches_available_tools() {
    let task = task();
    let disabled = build_role_prompt(&task, "reviewer", true);
    assert!(disabled.contains("do NOT run shell/terminal commands"));
    assert!(disabled.contains("VERDICT: PASS"));
    let codex = build_role_prompt(&task, "reviewer", false);
    assert!(!codex.contains("do NOT run shell/terminal commands"));
    assert!(codex.contains("read-only inspection only"));
    assert!(codex.contains("VERDICT: PASS"));
    assert!(codex.contains("Verified revision: abc123"));
    assert!(codex.contains("cargo test"));
}

fn compile_fixture(root: &Path) -> String {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/adapters/tests/harness.rs");
    let exe = root.join(format!("local harness{}", env::consts::EXE_SUFFIX));
    let output = Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .arg("--edition=2021")
        .arg(source)
        .arg("-o")
        .arg(&exe)
        .current_dir(root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    exe.into_os_string().into_string().unwrap()
}

#[cfg(unix)]
#[test]
fn capture_preserves_signal_exit() -> Result<()> {
    let root = tempdir()?;
    let output = run_capture(
        "/bin/sh",
        &["-c", "kill -TERM $$"],
        root.path(),
        std::time::Duration::from_secs(5),
    )?;
    assert_eq!(output.code, -i64::from(libc::SIGTERM));
    Ok(())
}

#[test]
fn supervised_worker_progress_checkpoint_and_fresh_continuation() -> Result<()> {
    use crate::store::{testing, RunLimits, StateStore};
    use crate::supervisor::UnattendedSupervisor;
    use std::time::Duration;
    let temp = tempdir()?;
    let binary = compile_fixture(temp.path());
    for case in [
        "active",
        "noise",
        "hard",
        "resume",
        "scope",
        "stale",
        "exhausted",
        "accounted",
        "index",
        "interrupted",
        #[cfg(windows)]
        "tree",
    ] {
        let root = temp.path().join(case);
        fs::create_dir(&root)?;
        testing::init_repo(&root)?;
        fs::write(root.join("help"), super::super::preflight::tests::HELP)?;
        let store = StateStore::new(&temp.path().join(format!("state-{case}")), &[&root])?;
        let spec = crate::models::TaskSpec {
            task_id: 1,
            title: "Worker time".into(),
            spec: format!("timer-{case}"),
            allowed_paths: vec!["calc.rs".into()],
            dod_commands: vec![vec!["git".into(), "diff".into(), "--check".into()]],
            verification: None,
            depends_on: vec![],
        };
        let cap = match case {
            "active" | "noise" | "scope" | "index" => 4,
            "hard" => 2,
            _ => 1,
        };
        let limits = RunLimits {
            worker_timeout_secs: Some(1),
            worker_max_time_secs: Some(cap),
            retries: Some(match case {
                "exhausted" => 0,
                "interrupted" => 2,
                _ => 1,
            }),
            tokens: (case == "accounted").then_some(21),
            ..Default::default()
        };
        let base = crate::disk_gate::snapshot_worktree(&root)?.rev_id;
        store.create_limited_run(
            case,
            &root,
            &root,
            &base,
            &[spec],
            5,
            2.0,
            "first",
            None,
            limits,
        )?;
        let worker = RoleBinding {
            harness: "omp".into(),
            model: "provider/model".into(),
            effort: "high".into(),
        };
        let policy = RuntimePolicy {
            approval: "auto".into(),
            worker: worker.clone(),
            reviewer: RoleBinding {
                model: "provider/independent".into(),
                ..worker.clone()
            },
            ..Default::default()
        };
        let adapter = OmpAdapter {
            binary: Some(binary.clone()),
            approval: "auto".into(),
            ..Default::default()
        };
        let mut sup = UnattendedSupervisor::new(
            &store,
            [("omp".into(), Box::new(adapter) as Box<dyn HarnessAdapter>)].into(),
            policy,
            Duration::from_millis(10),
        );
        let tick = sup.step_once(case, 1)?;
        let attempts = store.list_attempts(case)?;
        assert_eq!(attempts.len(), 1, "{case}: {tick:?}");
        let task = store.get_task(case, 1)?;
        let file = root.join("calc.rs");
        if case == "active" {
            assert_eq!(task.status, TaskStatus::Verified, "{tick:?}");
            assert_eq!(fs::read_to_string(file)?, "finished\n");
            assert_eq!(store.limit_status(case)?["retries_used"], 0);
            continue;
        }
        let decisions = store.list_decisions(case, true)?;
        if case == "index" {
            assert!(decisions.is_empty(), "{decisions:?}");
            assert_eq!(
                store.list_outbox(case)?[0].status,
                OutboxStatus::ReconcileHold
            );
            continue;
        }
        assert_eq!(decisions.len(), 1, "{case}: {tick:?}");
        let d = &decisions[0];
        if case == "scope" {
            assert_eq!(d.requested_permission, "write_outside_allowed_paths");
            assert_eq!(
                store.list_outbox(case)?[0].status,
                OutboxStatus::ReconcileHold
            );
            continue;
        }
        assert_eq!(
            attempts[0].outcome.as_deref(),
            Some("worker_timeout"),
            "{case}: {tick:?}"
        );
        assert_eq!(d.requested_permission, "worker_timeout");
        assert_eq!(d.target, testing::revision(&store, case)?);
        assert_eq!(task.status, TaskStatus::BlockedDecision);
        assert!(task.reported_rev.is_none() && task.verified_rev.is_none());
        assert!(attempts[0].session_id.is_some(), "{case}");
        let mut epoch = sup.resume_and_reconcile(case, "second")?.epoch;
        assert!(!sup.step_once(case, epoch)?.progressed);
        assert_eq!(store.list_attempts(case)?.len(), 1);
        assert_eq!(store.limit_status(case)?["worker_max_time_secs"], cap);
        let decide = |note| store.resolve_decision(case, 1, d.decision_id, true, note);
        assert!(decide(" ").is_err());
        if case == "accounted" {
            assert_eq!(store.get_run(case)?.cost_usd, 0.02);
            assert_eq!(store.limit_status(case)?["tokens_used"], 21);
            assert_eq!(
                store.limit_reason(case, None)?,
                Some("token_budget_exhausted")
            );
            assert!(decide("inspected").is_err());
        } else if case == "tree" {
            let pid = fs::read_to_string(file)?.parse()?;
            assert!(crate::process_fence::verify_process_exited(Some(pid), None).confirmed_exited);
        } else if case == "exhausted" {
            assert!(decide("inspected").is_err());
        } else if case == "noise" || case == "hard" {
            if case == "hard" {
                assert!(fs::read_to_string(&file)?.starts_with("step "));
            }
            store.resolve_decision(case, 1, d.decision_id, false, "keep stopped")?;
            assert_eq!(store.get_task(case, 1)?.status, TaskStatus::Rejected);
        } else {
            assert_eq!(fs::read_to_string(&file)?, "preserved\n");
            fs::write(&file, "changed\n")?;
            assert!(decide("stale").is_err());
            fs::write(&file, "preserved\n")?;
            decide("verified exit, effects, edits and provider usage")?;
            assert!(decide("replayed approval").is_err());
            if case == "stale" {
                fs::write(&file, "after approval\n")?;
            } else if case == "interrupted" {
                let a = store
                    .schedule_action(case, epoch, 1, ActionKind::WorkerTurn, None, None)?
                    .unwrap();
                store
                    .reserve_action(case, epoch, a.action_id, "worker", &worker, None, || Ok(()))?;
                epoch = sup.resume_and_reconcile(case, "third")?.epoch;
                let interruption = &store.list_decisions(case, true)?[0];
                assert_eq!(interruption.requested_permission, "launch_interrupted");
                store.resolve_decision(
                    case,
                    1,
                    interruption.decision_id,
                    true,
                    "no prompt sent",
                )?;
            }
            let next = sup.step_once(case, epoch)?;
            let task = store.get_task(case, 1)?;
            if case == "stale" {
                assert_eq!(task.status, TaskStatus::BlockedDecision, "{next:?}");
                assert_eq!(fs::read_to_string(file)?, "after approval\n");
                assert!(store.list_attempts(case)?[1].pid.is_none());
            } else {
                assert_eq!(
                    task.status,
                    TaskStatus::Verified,
                    "{next:?} {:?}",
                    store.list_decisions(case, true)?
                );
                assert_eq!(fs::read_to_string(file)?, "continued\n");
                assert_eq!(
                    store.limit_status(case)?["retries_used"],
                    if case == "interrupted" { 2 } else { 1 }
                );
                if case == "resume" {
                    let reports = sup.run_until_idle(case, epoch, 3)?;
                    assert_eq!(
                        store.get_run(case)?.status,
                        RunStatus::Completed,
                        "{reports:?}"
                    );
                    let all = store.list_attempts(case)?;
                    assert_eq!(all[2].outcome.as_deref(), Some("pass"));
                    assert_ne!(all[0].session_id, all[1].session_id);
                    assert_ne!(all[0].session_id, all[2].session_id);
                }
            }
        }
    }
    Ok(())
}

#[test]
fn omp_second_probe_can_revoke_capacity_before_worker_or_reviewer_spawn() -> Result<()> {
    use crate::store::{testing, StateStore};
    use crate::supervisor::UnattendedSupervisor;

    let dir = tempdir()?;
    let binary = compile_fixture(dir.path());
    let host = tempdir()?;
    let global = tempdir()?;
    for role in ["worker", "reviewer"] {
        let root = dir.path().join(role);
        fs::create_dir(&root)?;
        testing::init_repo(&root)?;
        fs::write(root.join("help"), super::super::preflight::tests::HELP)?;
        fs::write(
            root.join(".git/late-floor.json"),
            r#"{"version":1,"min_cpu_threads":65535}"#,
        )?;
        let state = tempdir()?;
        let store = StateStore::new(state.path(), &[&root])?;
        let spec = crate::models::TaskSpec {
            task_id: 1,
            title: "Fix".into(),
            spec: "Fix add".into(),
            allowed_paths: vec!["calc.rs".into()],
            dod_commands: vec![],
            verification: None,
            depends_on: vec![],
        };
        let turns = if role == "worker" { 1 } else { 2 };
        store.create_run(
            role,
            &root,
            &root,
            &crate::disk_gate::snapshot_worktree(&root)?.rev_id,
            &[spec],
            turns,
            1.0,
            "mgr",
            Some((global.path(), host.path())),
        )?;
        if role == "reviewer" {
            testing::report(&store, role, 1)?;
            testing::certify(
                &store,
                role,
                1,
                Some((None, ActionKind::ReviewerTurn, None)),
            )?;
        }
        let worker = RoleBinding {
            harness: "omp".into(),
            model: "provider/model".into(),
            effort: "high".into(),
        };
        let policy = RuntimePolicy {
            approval: "auto".into(),
            reviewer: RoleBinding {
                model: "provider/independent".into(),
                ..worker.clone()
            },
            worker,
            ..Default::default()
        };
        let adapter = OmpAdapter {
            binary: Some(binary.clone()),
            approval: "auto".into(),
            ..Default::default()
        };
        let mut sup = UnattendedSupervisor::new(
            &store,
            [("omp".into(), Box::new(adapter) as Box<dyn HarnessAdapter>)].into(),
            policy,
            std::time::Duration::ZERO,
        );
        sup.step_once(role, 1)?;
        assert!(root.join(".chaldea-settings.json").is_file());
        assert!(!root.join(".git/spawned").exists());
        let decision = store.list_decisions(role, true)?.pop().unwrap();
        assert_eq!(decision.requested_permission, "launch_interrupted");
        assert!(decision.reason.contains("CPU threads"), "{decision:?}");
        assert_eq!(
            store.list_outbox(role)?.last().unwrap().status,
            OutboxStatus::Failed
        );
        assert!(!sup.step_once(role, 1)?.progressed);
        let run = store.get_run(role)?;
        assert_eq!(
            (run.turns_used, run.active_writer_attempt_id),
            (turns, None)
        );
        assert_eq!(store.limit_status(role)?["retries_used"], 0);
        assert!(store.resource_slots(role, None)?["slots"]
            .as_array()
            .unwrap()
            .is_empty());
    }
    Ok(())
}

#[test]
fn omp_supervised_subprocess_binds_role_tools_session_and_usage() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let state = tempdir()?;
    let store = crate::store::StateStore::new(state.path(), &[root])?;
    let mut adapter = OmpAdapter {
        binary: Some(compile_fixture(root)),
        ..Default::default()
    };
    let mut ids = Vec::new();
    let guard = Supervision {
        store: &store,
        permit: &crate::resources::Permit::default(),
    };
    crate::store::testing::init_repo(root)?;
    for role in ["worker", "reviewer"] {
        let spec = crate::models::TaskSpec {
            task_id: 1,
            title: "Fix".into(),
            spec: "Fix add".into(),
            allowed_paths: vec!["calc.rs".into()],
            dod_commands: vec![],
            verification: None,
            depends_on: vec![],
        };
        store.create_run(role, root, root, "base", &[spec], 2, 1.0, "mgr", None)?;
        let kind = if role == "worker" {
            ActionKind::WorkerTurn
        } else {
            crate::store::testing::report(&store, role, 1)?;
            crate::store::testing::certify(&store, role, 1, None)?;
            ActionKind::ReviewerTurn
        };
        let a = store
            .schedule_action(role, 1, 1, kind, None, None)?
            .unwrap();
        let binding = RoleBinding {
            harness: "omp".into(),
            model: "provider/model".into(),
            effort: "high".into(),
        };
        let ((action, attempt), ()) =
            store.reserve_action(role, 1, a.action_id, role, &binding, None, || Ok(()))?;
        let request = TurnRequest {
            run: &store.get_run(role)?,
            task: &store.get_task(role, 1)?,
            action: &action,
            attempt: &attempt,
            role,
            model: &binding.model,
            effort: &binding.effort,
            resume_session_id: None,
            assignment: None,
        };
        let denied = |adapter: &mut OmpAdapter| {
            assert!(adapter
                .execute_turn(request, Some(&mut |_, _, _| panic!("unauthorized prompt")))
                .is_err());
            assert!(adapter
                .execute_supervised(request, guard, &mut |_, _, _| panic!("unauthorized prompt"))
                .is_err());
        };
        if role == "worker" {
            assert!(!adapter.preflight(role, root, &[]).ok);
            denied(&mut adapter);
            adapter.approval = "auto".into();
            denied(&mut adapter);
            let help = super::super::preflight::tests::HELP;
            fs::write(root.join("help"), help.replace("  edit ", "  other "))?;
            assert!(
                !adapter
                    .preflight(role, root, &request.task.allowed_paths)
                    .ok
            );
            let readonly = adapter.preflight(role, root, &[]);
            assert!(readonly.ok && readonly.role == "worker");
            let empty = TaskRecord {
                allowed_paths: vec![],
                ..request.task.clone()
            };
            let read = adapter.execute_turn(
                TurnRequest {
                    task: &empty,
                    ..request
                },
                None,
            )?;
            assert!(read.reported);
            assert_eq!(read.execution.unwrap().write_policy, WritePolicy::ReadOnly);
            fs::write(root.join("help"), help)?;
            adapter.check_auth = true;
            denied(&mut adapter);
            adapter.check_auth = false;
            assert_eq!(store.list_attempts(role)?[0].status, "reserved");
        }
        let result = adapter.execute_supervised(request, guard, &mut |pid, marker, _| {
            store.authorize_prompt(&attempt, 1, pid, marker)
        })?;
        assert_eq!(result.status, "completed", "{}", result.summary);
        assert_eq!(result.reported, role == "worker");
        assert_eq!(
            result.execution.unwrap().write_policy,
            if role == "worker" {
                WritePolicy::PostAudit
            } else {
                WritePolicy::ReadOnly
            }
        );
        assert_eq!(
            result.verdict.as_deref(),
            (role == "reviewer").then_some("pass")
        );
        assert_eq!(
            (
                result.input_tokens,
                result.output_tokens,
                result.observed_cost_usd
            ),
            (Some(17), Some(4), Some(0.02))
        );
        ids.push(result.session_id.unwrap());
        store.reconcile_action(role, 1, action.action_id, Some(true), result.cost_usd)?;
        if role == "worker" {
            store.receive_delivery_and_schedule(
                role,
                1,
                1,
                1,
                crate::models::DeliveryOutcome::WorkerExited,
                crate::models::DeliveryOptions {
                    attempt_id: Some(attempt.attempt_id),
                    rev: Some("base"),
                    reported: false,
                    ..Default::default()
                },
            )?;
            let next = store
                .schedule_action(role, 1, 1, kind, None, None)?
                .unwrap();
            let ((action, attempt), ()) =
                store.reserve_action(role, 1, next.action_id, role, &binding, None, || Ok(()))?;
            let resumed = TurnRequest {
                action: &action,
                attempt: &attempt,
                run: &store.get_run(role)?,
                resume_session_id: Some(&ids[0]),
                ..request
            };
            let again = adapter.execute_supervised(resumed, guard, &mut |pid, marker, _| {
                store.authorize_prompt(&attempt, 1, pid, marker)
            })?;
            assert_eq!(again.session_id.as_ref(), Some(&ids[0]));
            assert!(again.reported);
            store.reconcile_action(role, 1, action.action_id, Some(true), again.cost_usd)?;
            store.receive_delivery_and_schedule(
                role,
                1,
                2,
                1,
                crate::models::DeliveryOutcome::WorkerExited,
                crate::models::DeliveryOptions {
                    attempt_id: Some(attempt.attempt_id),
                    rev: Some("base"),
                    reported: true,
                    ..Default::default()
                },
            )?;
        }
    }
    assert_ne!(ids[0], ids[1]);
    Ok(())
}

#[test]
fn execute_stdin_timeout_stale_epoch_prespawn_and_reconcile() -> Result<()> {
    let temp = tempdir()?;
    let root = temp.path();
    let binary = Some(compile_fixture(root));
    let run = RunRecord {
        run_id: "r-agy".into(),
        repo_root: root.display().to_string(),
        worktree_path: root.display().to_string(),
        base_rev: "head0".into(),
        budget_max_turns: 4,
        budget_max_usd: 2.0,
        turns_used: 1,
        cost_usd: 0.0,
        status: RunStatus::Active,
        owner_epoch: 1,
        owner_id: "sup-1".into(),
        lease_heartbeat_at: String::new(),
        active_writer_attempt_id: Some(1),
        active_writer_task_id: Some(1),
        completions: 0,
        orca_attached: false,
        created_at: String::new(),
        updated_at: String::new(),
    };
    let task = TaskRecord {
        status: TaskStatus::Running,
        verified_rev: None,
        reported_rev: None,
        dod_commands: vec![],
        ..task()
    };
    let action = OutboxRecord {
        run_id: run.run_id.clone(),
        action_id: 1,
        task_id: 1,
        kind: ActionKind::WorkerTurn,
        epoch: 1,
        status: OutboxStatus::DispatchedUnknown,
        payload: json!({}),
        attempt_id: Some(1),
        external_session_id: None,
        created_at: String::new(),
        updated_at: String::new(),
    };
    let attempt = AttemptRecord {
        run_id: run.run_id.clone(),
        attempt_id: 1,
        task_id: 1,
        action_id: 1,
        role: "worker".into(),
        harness: "agy".into(),
        model: "gemini-4-hydrogen-low".into(),
        effort: "low".into(),
        session_id: None,
        pid: None,
        pid_start_time: None,
        status: "running".into(),
        exit_code: None,
        outcome: None,
        report_path: None,
        started_at: String::new(),
        ended_at: None,
    };
    let req = TurnRequest {
        run: &run,
        task: &task,
        action: &action,
        attempt: &attempt,
        role: "worker",
        model: &attempt.model,
        effort: &attempt.effort,
        resume_session_id: None,
        assignment: Some("Managed turn: mode=off\n"),
    };
    let mut agy = AgyAdapter {
        binary: binary.clone(),
        timeout_seconds: 10.0,
        ..AgyAdapter::default()
    };
    assert!(agy.preflight("worker", root, &task.allowed_paths).ok);
    let outside = TaskRecord {
        allowed_paths: vec!["../outside".into()],
        ..task.clone()
    };
    assert!(!agy.preflight("worker", root, &outside.allowed_paths).ok);
    for invalid in [
        TurnRequest {
            task: &outside,
            ..req
        },
        TurnRequest {
            role: "reviewer",
            ..req
        },
    ] {
        let refused = agy.execute_turn(invalid, None)?;
        assert_eq!(refused.status, "failed");
        assert!(refused.pid.is_none() && refused.execution.is_none());
    }
    let response = root.join("response");
    let received = root.join("received");
    let cid = "11111111-2222-3333-4444-555555555555";
    fs::write(
        &response,
        format!(
            "{}\n{}\n",
            json!({"event":"init","conversation_id":cid}),
            json!({"event":"result","result":{"conversation_id":cid,"status":"SUCCESS","response":"Done"}})
        ),
    )?;
    let ok = agy.execute_turn(req, None)?;
    assert_eq!(ok.status, "completed", "{}", ok.summary);
    assert!(ok.reported);
    assert_eq!(ok.session_id.as_deref(), Some(cid));
    let payload = fs::read_to_string(&received)?;
    assert_eq!(payload.lines().count(), 1);
    let message: Value = serde_json::from_str(&payload)?;
    assert_eq!(message["event"], "user");
    assert!(message["message"]["content"]
        .as_str()
        .unwrap()
        .starts_with("Managed turn: mode=off\nYou are the Chaldea worker"));
    assert!(message["message"]["content"]
        .as_str()
        .unwrap()
        .contains("Fix add"));

    let bad = agy.execute_turn(
        TurnRequest {
            effort: "not-a-real-effort",
            ..req
        },
        None,
    )?;
    assert_eq!(bad.status, "failed");
    assert!(bad.summary.contains("pre-spawn failure") && bad.pid.is_none());
    let over = RunRecord {
        cost_usd: run.budget_max_usd,
        ..run.clone()
    };
    let exhausted = agy.execute_turn(TurnRequest { run: &over, ..req }, None)?;
    assert_eq!(exhausted.status, "budget_exceeded");
    assert!(exhausted.pid.is_none());

    fs::write(root.join("hang"), "")?;
    agy.timeout_seconds = 0.3;
    let timed = agy.execute_turn(req, None)?;
    assert_eq!(timed.status, "unknown");
    assert_eq!(
        is_pid_alive(timed.pid.unwrap(), timed.pid_start_time.as_deref()),
        Some(false)
    );
    agy.timeout_seconds = 10.0;
    let mut spawned = None;
    let err = agy
        .execute_turn(
            TurnRequest {
                resume_session_id: Some("old-session"),
                ..req
            },
            Some(&mut |pid, marker, sid| {
                assert!(sid.is_none());
                spawned = Some((pid, marker.map(str::to_owned)));
                Err(StaleEpochError("epoch bumped".into()).into())
            }),
        )
        .unwrap_err();
    assert!(err.is::<StaleEpochError>());
    let (pid, marker) = spawned.unwrap();
    assert_eq!(is_pid_alive(pid, marker.as_deref()), Some(false));
    fs::remove_file(root.join("hang"))?;

    for (cancel, after_callback) in [(true, false), (false, false), (true, true), (false, true)] {
        let state = tempdir()?;
        let store = crate::store::StateStore::new(state.path(), &[root])?;
        let spec = crate::models::TaskSpec {
            task_id: 1,
            title: task.title.clone(),
            spec: task.spec.clone(),
            allowed_paths: task.allowed_paths.clone(),
            dod_commands: vec![],
            verification: None,
            depends_on: vec![],
        };
        let id = "startup";
        store.create_run(id, root, root, "base", &[spec], 1, 0.0, "first", None)?;
        let a = store
            .schedule_action(id, 1, 1, ActionKind::WorkerTurn, None, None)?
            .unwrap();
        let ((action, attempt), ()) = store.reserve_action(
            id,
            1,
            a.action_id,
            "worker",
            &RoleBinding::default(),
            None,
            || Ok(()),
        )?;
        let request = TurnRequest {
            run: &store.get_run(id)?,
            action: &action,
            attempt: &attempt,
            task: &store.get_task(id, 1)?,
            ..req
        };
        fs::write(&received, "")?;
        let mut started = None;
        let guard = Supervision {
            store: &store,
            permit: &crate::resources::Permit::default(),
        };
        let result = agy.execute_supervised(request, guard, &mut |pid, marker, _| {
            started = Some((pid, marker.map(str::to_owned)));
            if after_callback {
                store.authorize_prompt(&attempt, 1, pid, marker)?;
            }
            if cancel {
                store.cancel_run(id)?;
            } else {
                store.restart_manager(id, "second")?;
            }
            if after_callback {
                Ok(())
            } else {
                store.authorize_prompt(&attempt, 1, pid, marker)
            }
        });
        assert!(result.is_err());
        assert!(fs::read(&received)?.is_empty());
        let (pid, marker) = started.unwrap();
        assert_eq!(is_pid_alive(pid, marker.as_deref()), Some(false));
        assert!(store.abort_launch(
            &attempt,
            if cancel { 1 } else { 2 },
            "launch_interrupted",
            "stopped"
        )?);
        assert!(store.get_run(id)?.active_writer_attempt_id.is_none());
        assert_eq!(store.list_outbox(id)?[0].status, OutboxStatus::Failed);
    }

    assert_eq!(agy.reconcile_unknown(&run, &action, None), Some(false));
    assert_eq!(agy.reconcile_unknown(&run, &action, Some(&attempt)), None);
    let mut finished = AttemptRecord {
        pid: ok.pid,
        pid_start_time: ok.pid_start_time,
        session_id: Some("cid-1".into()),
        ..attempt.clone()
    };
    assert_eq!(agy.reconcile_unknown(&run, &action, Some(&finished)), None);
    finished.session_id = None;
    assert_eq!(agy.reconcile_unknown(&run, &action, Some(&finished)), None);
    let live = AttemptRecord {
        pid: Some(std::process::id()),
        pid_start_time: get_process_start_marker(std::process::id()),
        session_id: Some("cid-1".into()),
        ..attempt.clone()
    };
    assert_eq!(agy.reconcile_unknown(&run, &action, Some(&live)), None);

    fs::write(
        &response,
        r#"{"event":"result","result":{"status":"ERROR","error":"permission check failed"}}"#,
    )?;
    let blocked = agy.execute_turn(req, None)?;
    assert_eq!(blocked.status, "permission_denied");
    assert_eq!(blocked.permission_request.unwrap()["target"], "task:1");
    fs::write(&response, r#"{"event":"init"}"#)?;
    assert_eq!(agy.execute_turn(req, None)?.status, "failed");

    let mut claude = ClaudeAdapter {
        binary: binary.clone(),
        ..ClaudeAdapter::default()
    };
    let mut codex = CodexAdapter {
        binary,
        ..CodexAdapter::default()
    };
    #[cfg(windows)]
    {
        fs::write(root.join("exit_ctrl_c"), "")?;
        let interrupted = codex.execute_turn(req, None)?;
        assert_eq!(interrupted.status, "failed");
        assert_eq!(interrupted.exit_code, Some(3_221_225_786));
        fs::remove_file(root.join("exit_ctrl_c"))?;
    }

    let review_action = OutboxRecord {
        kind: ActionKind::ReviewerTurn,
        ..action.clone()
    };
    let review_attempt = AttemptRecord {
        role: "reviewer".into(),
        ..attempt.clone()
    };
    let review_req = TurnRequest {
        role: "reviewer",
        action: &review_action,
        attempt: &review_attempt,
        ..req
    };
    let empty_scope = TaskRecord {
        allowed_paths: vec![],
        ..task.clone()
    };
    fs::write(root.join("help"), "--print --output-format --permission-mode --permission-prompts --disallowedTools --max-budget-usd --resume --verbose --restricted --strict-mcp-config --tools --json --sandbox read-only --cd resume --config")?;
    for adapter in [&claude as &dyn HarnessAdapter, &codex] {
        let readonly = adapter.preflight("worker", root, &[]);
        assert!(readonly.ok && readonly.role == "worker" && readonly.reason.contains("read-only"));
        assert!(!adapter.preflight("worker", root, &task.allowed_paths).ok);
    }
    let cases: [(&mut dyn HarnessAdapter, WritePolicy, &str, &str); 3] = [
        (
            &mut claude,
            WritePolicy::PathRules,
            r#"{"type":"result","result":"VERDICT: PASS"}"#,
            r#"{"type":"error"}"#,
        ),
        (
            &mut codex,
            WritePolicy::PostAudit,
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"VERDICT: PASS"}}"#,
            r#"{"type":"turn.failed","error":{}}"#,
        ),
        (
            &mut agy,
            WritePolicy::PostAudit,
            r#"{"event":"result","result":{"status":"SUCCESS","response":"VERDICT: PASS"}}"#,
            r#"{"event":"error"}"#,
        ),
    ];
    for (adapter, policy, pass, failure) in cases {
        fs::write(&response, "")?;
        let empty = adapter.execute_turn(req, None)?;
        assert_eq!(empty.exit_code, Some(0));
        assert_eq!(empty.status, "failed");
        assert!(!empty.reported);

        fs::write(&response, pass.replace("VERDICT: PASS", "Fixed add"))?;
        let worker = adapter.execute_turn(req, None)?;
        assert!(worker.reported && worker.status == "completed");
        assert_eq!(worker.execution.unwrap().write_policy, policy);
        let readonly = adapter.execute_turn(
            TurnRequest {
                task: &empty_scope,
                ..req
            },
            None,
        )?;
        assert_eq!(
            readonly.execution.unwrap().write_policy,
            WritePolicy::ReadOnly
        );
        for (line, status) in [
            ("BLOCKED: CONTEXT GAP", "context_gap"),
            ("BLOCKED: AMBIGUOUS", "ambiguous"),
            ("BLOCKED: AMBIGUOUS\\nResolved", "completed"),
        ] {
            let text = format!("{}\\r{line}\\n", "x".repeat(500));
            fs::write(&response, pass.replace("VERDICT: PASS", &text))?;
            let result = adapter.execute_turn(req, None)?;
            assert_eq!(result.status, status);
            assert_eq!(result.reported, status == "completed");
        }
        assert_eq!(adapter.execute_turn(review_req, None)?.status, "failed");

        fs::write(&response, format!("{pass}\n{failure}"))?;
        let failed = adapter.execute_turn(review_req, None)?;
        assert_eq!(failed.exit_code, Some(0));
        assert_eq!(failed.status, "failed");
        assert_eq!(failed.verdict, None);
        assert!(!adapter.execute_turn(req, None)?.reported);

        let prose = pass.replace("VERDICT: PASS", "Investigating HTTP 429");
        fs::write(&response, format!("{prose}\n{failure}"))?;
        assert_eq!(adapter.execute_turn(req, None)?.status, "failed");
    }

    fs::write(
        &response,
        r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Investigating HTTP 429"}]}}
        {"type":"result","subtype":"error_max_turns","permission_denials":[{"tool_name":"Write"}]}"#,
    )?;
    let denied = claude.execute_turn(req, None)?;
    assert_eq!(denied.status, "permission_denied");
    assert_eq!(
        denied.permission_request.unwrap()["requested_permission"],
        "Write"
    );

    let mixed: [(&mut dyn HarnessAdapter, &str, &str, &str); 3] = [
        (
            &mut claude,
            r#"{"type":"result","subtype":"error_max_turns","permission_denials":[{"tool_name":"Write"}]}"#,
            r#"{"type":"error","error":{"message":"429; resets in 2h"}}"#,
            "Write",
        ),
        (
            &mut codex,
            r#"{"type":"turn.failed","error":{"message":"Sandbox denied"}}"#,
            r#"{"type":"error","message":"Too many requests; resets in 2h"}"#,
            "sandbox_elevation",
        ),
        (
            &mut agy,
            r#"{"event":"error","error":"permission check failed"}"#,
            r#"{"event":"result","result":{"status":"ERROR","error":"RESOURCE_EXHAUSTED; resets in 2h"}}"#,
            "agy_event_error",
        ),
    ];
    for (adapter, denial, rate, tool) in mixed {
        fs::write(&response, rate)?;
        let limited = adapter.execute_turn(req, None)?;
        assert_eq!(limited.status, "rate_limit");
        assert_eq!(limited.rate_limit_reset.as_deref(), Some("resets in 2h"));

        fs::write(&response, format!("{denial}\n{rate}"))?;
        let denied = adapter.execute_turn(req, None)?;
        assert_eq!(denied.status, "permission_denied");
        assert_eq!(
            denied.permission_request.unwrap()["requested_permission"],
            tool
        );
        assert!(denied.rate_limit_reset.is_none());
    }

    fs::write(
        &response,
        r#"{"type":"result","session_id":"c-1","permission_denials":[{"tool_name":"Write","tool_input":{"path":"test"}}],"total_cost_usd":1.25}"#,
    )?;
    let denied = claude.execute_turn(req, None)?;
    assert_eq!(denied.status, "permission_denied");
    let permission = denied.permission_request.unwrap();
    assert_eq!(permission["requested_permission"], "Write");
    assert_eq!(permission["target"], r#"{"path": "test"}"#);
    assert_eq!(denied.cost_usd, 1.25);
    fs::write(
        &response,
        r#"{"type":"result","permission_denials":[{"tool_name":"Write","tool_input":{"file_path":"calc.rs","content":"LONG"}}]}"#.replace("LONG", &"한".repeat(4096)),
    )?;
    let denied = claude.execute_turn(req, None)?;
    assert_eq!(denied.status, "permission_denied");
    let permission = denied.permission_request.unwrap();
    let target = permission["target"].as_str().unwrap();
    assert!(target.starts_with(r#"{"file_path": "calc.rs", "content": "한"#));
    assert_eq!(target.chars().count(), 200);
    fs::write(
        &response,
        r#"{"type":"error","message":"Sandbox denied writing file"}"#,
    )?;
    let denied = codex.execute_turn(req, None)?;
    assert_eq!(denied.status, "permission_denied");
    assert_eq!(
        denied.permission_request.unwrap()["requested_permission"],
        "sandbox_elevation"
    );
    fs::write(
        &response,
        r#"{"type":"error","message":"429 quota exceeded; resets in 2h"}"#,
    )?;
    let limited = codex.execute_turn(req, None)?;
    assert_eq!(limited.status, "rate_limit");
    assert_eq!(limited.rate_limit_reset.as_deref(), Some("resets in 2h"));

    fs::write(root.join("flood"), "")?;
    fs::write(
        &response,
        r#"{"type":"item.completed","item":{"text":"VERDICT: PASS"}}"#,
    )?;
    let large = TaskRecord {
        spec: "한".repeat(50000),
        ..task.clone()
    };
    let review = codex.execute_turn(
        TurnRequest {
            task: &large,
            ..review_req
        },
        None,
    )?;
    assert_eq!(review.status, "completed");
    assert_eq!(review.verdict.as_deref(), Some("pass"));
    assert!(!review.reported);
    assert!(fs::read_to_string(&received)?.contains(&large.spec));

    fs::write(root.join("prefix_only"), "")?;
    let truncated = TaskRecord {
        spec: "x".repeat(4 * 1024 * 1024),
        ..large
    };
    let result = codex.execute_turn(
        TurnRequest {
            task: &truncated,
            ..review_req
        },
        None,
    )?;
    assert_eq!(result.status, "unknown", "{}", result.summary);
    assert!(result.summary.contains("partially sent"));
    assert!(result.verdict.is_none() && !result.reported && result.session_id.is_none());
    Ok(())
}
