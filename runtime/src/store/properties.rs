//! Bounded operation histories, ordered by length. Each assertion identifies the
//! first failing prefix; expected limits and outcomes do not use runtime predicates.
use super::*;
use crate::trace_export::{export_runtime_trace, replay_with_lean_checker};
use tempfile::{tempdir, TempDir};
use ActionKind::{CoordinatorTurn, ReviewerTurn, WorkerTurn};
use DeliveryOutcome::{PermissionDenied, ReviewerPass, WorkerExited};

const ID: &str = "properties";

fn start(turns: i64, usd: f64, git: bool) -> Result<(TempDir, StateStore)> {
    let tmp = tempdir()?;
    let root = tmp.path().join("repo");
    fs::create_dir(&root)?;
    let mut task = TaskSpec {
        task_id: 1,
        title: "Repair x".into(),
        spec: "Repair x.rs".into(),
        allowed_paths: vec!["x.rs".into()],
        dod_commands: vec![],
        verification: None,
        depends_on: vec![],
    };
    if git {
        testing::init_repo(&root)?;
        task.dod_commands
            .push(vec!["git".into(), "diff".into(), "--check".into()]);
    }
    let store = StateStore::new(&tmp.path().join("state"), &[&root])?;
    store.create_run(ID, &root, &root, "base", &[task], turns, usd, "first", None)?;
    Ok((tmp, store))
}

fn dispatch(store: &StateStore, epoch: i64, action: i64, role: &str) -> Result<i64> {
    let (_, attempt) = store.dispatch_action(ID, epoch, action, role, "offline", "s", "m", None)?;
    Ok(attempt.attempt_id)
}

fn exit(attempt: i64) -> DeliveryOptions<'static> {
    DeliveryOptions {
        attempt_id: Some(attempt),
        rev: Some("r"),
        ..Default::default()
    }
}

fn snapshot(store: &StateStore) -> Result<Value> {
    Ok(json!({
        "run": store.get_run(ID)?, "task": store.get_task(ID, 1)?,
        "outbox": store.list_outbox(ID)?, "attempts": store.list_attempts(ID)?,
        "decisions": store.list_decisions(ID, false)?, "events": store.read_raw_trace_events(ID)?
    }))
}

#[test]
fn delivery_id_is_durable_before_and_after_ack() -> Result<()> {
    // Redeliver immediately, after ACK, or after ACK and a manager handoff.
    for cut in 0..=2 {
        let (_tmp, store) = start(5, 0.0, false)?;
        store
            .schedule_action(ID, 1, 1, WorkerTurn, Some(1), None)?
            .context("first worker")?;
        let attempt = dispatch(&store, 1, 1, "worker")?;
        store.reconcile_action(ID, 1, 1, Some(true), 0.0)?;
        assert!(store
            .mark_delivery_acked(ID, 1, 9)
            .unwrap_err()
            .is::<InvariantViolationError>());
        let (accepted, next) = store.receive_delivery_and_schedule(
            ID,
            1,
            9,
            1,
            WorkerExited,
            DeliveryOptions {
                next_action: Some((Some(2), WorkerTurn, None)),
                ..exit(attempt)
            },
        )?;
        assert!(
            accepted && next.is_some_and(|a| a.action_id == 2),
            "cut={cut}"
        );
        if cut > 0 {
            store.mark_delivery_acked(ID, 1, 9)?;
        }
        let epoch = if cut == 2 {
            store.restart_manager(ID, "next")?.owner_epoch
        } else {
            1
        };
        let before = snapshot(&store)?;
        for outcome in [
            WorkerExited,
            PermissionDenied,
            DeliveryOutcome::DiskVerified,
        ] {
            let receipt = store.receive_delivery_and_schedule(
                ID,
                epoch,
                9,
                1,
                outcome,
                DeliveryOptions {
                    next_action: Some((Some(3), WorkerTurn, None)),
                    ..exit(attempt)
                },
            )?;
            assert_eq!(receipt, (false, None), "cut={cut} duplicate={outcome}");
        }
        assert_eq!(snapshot(&store)?, before, "cut={cut}");
        store.mark_delivery_acked(ID, epoch, 9)?;
        store.mark_delivery_acked(ID, epoch, 9)?;
        let events = store.read_raw_trace_events(ID)?;
        assert_eq!(
            events.iter().filter(|e| e["ev"] == "sendAck").count(),
            1,
            "cut={cut}"
        );
        // A different ID must still take effect on the same task.
        assert!(
            store
                .receive_delivery_and_schedule(
                    ID,
                    epoch,
                    10,
                    1,
                    PermissionDenied,
                    DeliveryOptions {
                        attempt_id: Some(0),
                        ..Default::default()
                    }
                )?
                .0
        );
        assert_eq!(store.get_task(ID, 1)?.status, TaskStatus::BlockedDecision);
    }
    Ok(())
}

#[test]
fn only_current_epoch_can_change_durable_state() -> Result<()> {
    let (_tmp, store) = start(8, 0.0, false)?;
    store.schedule_action(ID, 1, 1, WorkerTurn, Some(1), None)?;
    store.schedule_action(ID, 1, 1, CoordinatorTurn, Some(2), None)?;
    let attempt = dispatch(&store, 1, 1, "worker")?;
    for current in 2..=4 {
        assert_eq!(store.restart_manager(ID, "next")?.owner_epoch, current);
        let before = snapshot(&store)?;
        for epoch in (1..current).chain([current + 1]) {
            for (operation, result) in [
                (
                    "schedule",
                    store
                        .schedule_action(ID, epoch, 1, CoordinatorTurn, None, None)
                        .map(drop),
                ),
                (
                    "dispatch",
                    dispatch(&store, epoch, 2, "coordinator").map(drop),
                ),
                (
                    "settle",
                    store
                        .reconcile_action(ID, epoch, 1, Some(true), 1.0)
                        .map(drop),
                ),
                (
                    "receive",
                    store
                        .receive_delivery_and_schedule(ID, epoch, 1, 1, WorkerExited, exit(attempt))
                        .map(drop),
                ),
                ("ack", store.mark_delivery_acked(ID, epoch, 1)),
                ("heartbeat", store.heartbeat(ID, epoch)),
            ] {
                assert!(
                    result.unwrap_err().is::<StaleEpochError>(),
                    "current={current} epoch={epoch} op={operation}"
                );
            }
        }
        assert_eq!(snapshot(&store)?, before, "current={current}");
    }
    store.reconcile_action(ID, 4, 1, Some(true), 1.0)?;
    assert!(
        store
            .receive_delivery_and_schedule(ID, 4, 1, 1, WorkerExited, exit(attempt))?
            .0
    );
    store.mark_delivery_acked(ID, 4, 1)?;
    assert_eq!(store.get_run(ID)?.active_writer_attempt_id, None);
    replay(&store)
}

#[test]
fn restart_cannot_replenish_turns_or_cost() -> Result<()> {
    // One quarter dollar per settled worker, USD limit zero means uncapped.
    for turns in 0..=3 {
        for quarters in 0..=2 {
            let cap = if quarters == 0 {
                turns
            } else {
                turns.min(quarters)
            };
            let usd = quarters as f64 / 4.0;
            let (tmp, mut store) = start(turns, usd, false)?;
            for spent in 0..=cap {
                let epoch = spent + 1;
                let case = (turns, quarters, spent);
                let next = store.schedule_action(ID, epoch, 1, WorkerTurn, None, None)?;
                assert_eq!(
                    next.is_some(),
                    spent < cap,
                    "turns, quarters, spent={case:?}"
                );
                if let Some(action) = next {
                    let attempt = dispatch(&store, epoch, action.action_id, "worker")?;
                    store.reconcile_action(ID, epoch, action.action_id, Some(true), 0.25)?;
                    store.deliver(ID, epoch, 1, WorkerExited, exit(attempt))?;
                }
                store = StateStore::open(
                    &store.state_dir,
                    &[&tmp.path().join("repo")],
                    DEFAULT_DB_FILENAME,
                    false,
                )?;
                let run = store.restart_manager(ID, "resume")?;
                let used = (spent + 1).min(cap);
                assert_eq!(
                    (run.turns_used, run.cost_usd),
                    (used, used as f64 / 4.0),
                    "{case:?}"
                );
                assert_eq!(
                    (run.budget_max_turns, run.budget_max_usd),
                    (turns, usd),
                    "{case:?}"
                );
                let expected = if used == cap {
                    RunStatus::BudgetExhausted
                } else {
                    RunStatus::Active
                };
                assert_eq!(run.status, expected, "{case:?}");
            }
            assert_eq!(store.list_outbox(ID)?.len(), cap as usize);
            if turns == 3 && quarters == 2 {
                replay(&store)?;
            }
        }
    }
    Ok(())
}

#[test]
fn cancellation_blocks_standalone_nested_and_prepared_turns() -> Result<()> {
    for cut in 0..=2 {
        let (_tmp, store) = start(5, 0.0, false)?;
        if cut >= 1 {
            store
                .schedule_action(ID, 1, 1, WorkerTurn, Some(1), None)?
                .context("prepare")?;
        }
        let running = (cut == 2)
            .then(|| dispatch(&store, 1, 1, "worker"))
            .transpose()?;
        let prepared = store.list_outbox(ID)?.len();
        store.cancel_run(ID)?;
        for epoch in 1..=2 {
            if epoch == 2 {
                store.restart_manager(ID, "resume")?;
            }
            for kind in [WorkerTurn, ReviewerTurn, CoordinatorTurn] {
                assert!(
                    store
                        .schedule_action(ID, epoch, 1, kind, None, None)?
                        .is_none(),
                    "cut={cut} epoch={epoch} kind={kind}"
                );
            }
            if cut == 1 {
                assert!(dispatch(&store, epoch, 1, "worker")
                    .unwrap_err()
                    .is::<InvariantViolationError>());
            }
        }
        if let Some(attempt) = running {
            store.reconcile_action(ID, 2, 1, Some(true), 0.25)?;
            let next = store.deliver(
                ID,
                2,
                1,
                WorkerExited,
                DeliveryOptions {
                    next_action: Some((None, WorkerTurn, None)),
                    ..exit(attempt)
                },
            )?;
            assert!(next.is_none());
            replay(&store)?;
        }
        let run = store.get_run(ID)?;
        assert_eq!(run.status, RunStatus::Cancelled, "cut={cut}");
        assert_eq!(run.active_writer_attempt_id, None, "cut={cut}");
        assert_eq!(run.turns_used, prepared as i64, "cut={cut}");
        assert_eq!(store.list_outbox(ID)?.len(), prepared, "cut={cut}");
        assert_eq!(
            store.list_attempts(ID)?.len(),
            usize::from(running.is_some()),
            "cut={cut}"
        );
    }
    Ok(())
}

#[test]
fn only_the_active_scoped_worker_can_write() -> Result<()> {
    let (_tmp, store) = start(2, 0.0, false)?;
    for active in [false, true] {
        if active {
            store.schedule_action(ID, 1, 1, WorkerTurn, Some(1), None)?;
            dispatch(&store, 1, 1, "worker")?;
        }
        for (actor, tid, scoped) in [
            ("reviewer", 1, true),
            ("worker", 2, true),
            ("worker", 1, false),
            ("worker", 1, true),
        ] {
            let allowed = store.record_write_attempt(ID, actor, tid, scoped, "candidate")?;
            assert_eq!(
                allowed,
                active && (actor, tid, scoped) == ("worker", 1, true),
                "active={active} actor={actor} task={tid} scoped={scoped}"
            );
        }
    }
    Ok(())
}

#[test]
fn third_nonpass_requires_new_scope_before_another_turn() -> Result<()> {
    let (_tmp, store) = start(9, 0.0, true)?;
    for round in 1..=3 {
        testing::report(&store, ID, 1)?;
        let review =
            testing::certify(&store, ID, 1, Some((None, ReviewerTurn, None)))?.context("review")?;
        let attempt = dispatch(&store, 1, review.action_id, "reviewer")?;
        store.reconcile_action(ID, 1, review.action_id, Some(true), 0.0)?;
        let verdict = if round % 2 == 0 {
            "conditionalPass"
        } else {
            "requestChanges"
        };
        assert_eq!(
            store.record_review_changes_requested(ID, 1, 1, Some(attempt), verdict)?,
            (round, round == 3),
            "round={round}"
        );
        let task = store.get_task(ID, 1)?;
        assert_eq!(task.review_round, round);
        assert_eq!(
            (task.reported_rev, task.verified_rev, task.pass_rev),
            (None, None, None)
        );
        assert_eq!(
            task.status,
            if round < 3 {
                TaskStatus::Ready
            } else {
                TaskStatus::BlockedDecision
            }
        );
        assert_eq!(
            store.list_decisions(ID, true)?.len(),
            usize::from(round == 3)
        );
        assert!(store
            .schedule_action(ID, 1, 1, ReviewerTurn, None, None)?
            .is_none());
    }
    assert!(store
        .schedule_action(ID, 1, 1, WorkerTurn, None, None)?
        .is_none());
    assert!(store
        .record_review_changes_requested(ID, 1, 1, None, "requestChanges")
        .is_err());
    assert_eq!(store.get_task(ID, 1)?.review_round, 3);
    assert_eq!(
        store.list_decisions(ID, true)?[0].requested_permission,
        "new_scope_decision"
    );
    replay(&store)
}

#[test]
fn stale_verification_cannot_authorize_review_or_completion() -> Result<()> {
    let (_tmp, store) = start(4, 0.0, true)?;
    let rev = testing::report(&store, ID, 1)?;
    let run = store.get_run(ID)?;
    let task = store.get_task(ID, 1)?;
    let root = Path::new(&run.worktree_path);
    let admission = store.verification_admission(&run, &task, &rev)?;
    let checks = crate::disk_gate::run_checks(root, &admission.contract, Duration::from_secs(10))?;
    assert!(checks.passed);
    let before = snapshot(&store)?;
    fs::write(root.join("x.rs"), "fn changed() {}\n")?;
    let changed = testing::revision(&store, ID)?;
    assert_ne!(changed, rev);
    assert!(store
        .commit_checks(
            &task,
            1,
            admission,
            checks,
            Some((None, ReviewerTurn, None))
        )
        .is_err());
    assert!(store.verification_admission(&run, &task, &changed).is_err());
    assert!(store
        .schedule_action(ID, 1, 1, ReviewerTurn, None, None)?
        .is_none());
    assert_eq!(snapshot(&store)?, before);
    fs::remove_file(root.join("x.rs"))?;
    let review = testing::certify(&store, ID, 1, Some((None, ReviewerTurn, None)))?
        .context("fresh review")?;
    let verified = store.get_task(ID, 1)?;
    assert_eq!(verified.verified_rev.as_deref(), Some(rev.as_str()));
    // Independently vary both parts of the revision identity with well-formed values.
    for index in [0, rev.len() - 1] {
        let mut stale = rev.clone();
        let other = if rev.as_bytes()[index] == b'0' {
            "1"
        } else {
            "0"
        };
        stale.replace_range(index..=index, other);
        store.deliver(
            ID,
            1,
            1,
            ReviewerPass,
            DeliveryOptions {
                rev: Some(&stale),
                ..Default::default()
            },
        )?;
        assert_eq!(store.get_task(ID, 1)?, verified, "stale byte={index}");
        assert!(store.complete_task(ID, 1, 1).is_err(), "stale byte={index}");
    }
    let attempt = dispatch(&store, 1, review.action_id, "reviewer")?;
    store.reconcile_action(ID, 1, review.action_id, Some(true), 0.0)?;
    store.deliver(
        ID,
        1,
        1,
        ReviewerPass,
        DeliveryOptions {
            attempt_id: Some(attempt),
            rev: Some(&rev),
            ..Default::default()
        },
    )?;
    assert_eq!(store.complete_task(ID, 1, 1)?.review_round, 1);
    assert_eq!(store.complete_run(ID, 1)?.completions, 1);
    replay(&store)
}

fn replay(store: &StateStore) -> Result<()> {
    let checker = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../formal/.lake/build/bin")
        .join(format!("chaldea-trace{}", env::consts::EXE_SUFFIX));
    if !checker.is_file() {
        ensure!(
            env::var_os("CHALDEA_REQUIRE_LEAN").is_none(),
            "Missing checker: {}",
            checker.display()
        );
        return Ok(());
    }
    let path = store.state_dir.join("replay.json");
    let check = |trace: &Value, code: i32| -> Result<Value> {
        fs::write(&path, serde_json::to_vec(trace)?)?;
        let output = replay_with_lean_checker(&path, &checker)?;
        assert_eq!(output.status.code(), Some(code), "{trace}\n{output:?}");
        Ok(serde_json::from_slice(&output.stdout)?)
    };
    let run = store.get_run(ID)?;
    let mut trace = export_runtime_trace(store, ID, None)?;
    assert_eq!(
        check(&trace, 0)?,
        json!({
            "runStatus":run.status, "ownerEpoch":run.owner_epoch, "turnsUsed":run.turns_used,
            "completions":run.completions, "openDecisions":store.list_decisions(ID, true)?.len(),
            "firstDivergence":null
        }),
        "{trace}"
    );
    if run.status == RunStatus::Completed {
        let index = trace["events"]
            .as_array()
            .unwrap()
            .iter()
            .position(|event| event["payload"] == "diskVerified")
            .context("missing proof")?;
        // Mutate exactly one fact in the real trace. A parse failure is not a kill.
        for (key, bad) in [
            ("resultRev", json!(0)),
            ("attempt", json!(0)),
            ("observed", json!([])),
            ("green", json!(false)),
            ("from", json!("worker")),
        ] {
            let original = std::mem::replace(&mut trace["events"][index][key], bad);
            assert_eq!(check(&trace, 1)?["firstDivergence"], index, "mutant={key}");
            trace["events"][index][key] = original;
        }
    }
    Ok(())
}
