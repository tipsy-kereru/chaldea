//! Observations only. The retry episode controls execution; this ledger never does.
use super::{has_table, retry::FailureClass, RunRecord, TaskRecord};
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

fn revision(value: &str) -> Option<&str> {
    let (head, dirty) = value.split_once(':')?;
    (matches!(head.len(), 40 | 64)
        && dirty.len() == 16
        && head
            .bytes()
            .chain(dirty.bytes())
            .all(|b| b.is_ascii_hexdigit()))
    .then_some(value)
}

pub(super) fn observed(
    conn: &Connection,
    task: &TaskRecord,
    category: FailureClass,
    rev: Option<&str>,
) -> Result<()> {
    // Inside the accepted failure transaction, behind delivery deduplication and epoch fencing.
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS failure_history(
            id INTEGER PRIMARY KEY, run_id TEXT NOT NULL, task_id INTEGER NOT NULL,
            category TEXT NOT NULL, revision TEXT, attempt_id INTEGER NOT NULL,
            retry INTEGER NOT NULL CHECK(retry IN (0,1)),
            FOREIGN KEY(run_id,task_id) REFERENCES tasks(run_id,task_id) ON DELETE CASCADE);
         CREATE INDEX IF NOT EXISTS failure_history_by_run ON failure_history(run_id,task_id,category);",
    )?;
    // Attempts increase within a run, even across restarts. Never order by wall clock.
    conn.execute(
        "INSERT INTO failure_history(run_id,task_id,category,revision,retry,attempt_id)
         SELECT ?1,?2,?3,?4,?5,COALESCE(MAX(attempt_id),0) FROM attempts WHERE run_id=?1",
        params![
            task.run_id,
            task.task_id,
            serde_json::to_string(&category)?,
            rev.and_then(revision),
            task.consecutive_failures > 0
        ],
    )?;
    Ok(())
}

pub(super) fn note(conn: &Connection, task: &TaskRecord, category: FailureClass) -> Result<()> {
    // Only retry accounting can use an earlier report or the immediate worker exit.
    if task.reported_rev.is_some() {
        return observed(conn, task, category, task.reported_rev.as_deref());
    }
    let rev: Option<String> = conn
        .query_row(
            "SELECT json_extract(event_json,'$.rev') FROM trace_events
         WHERE seq=(SELECT MAX(seq) FROM trace_events) AND run_id=? AND actor='manager'
           AND ev='receiveDelivery' AND json_extract(event_json,'$.taskId')=?
           AND json_extract(event_json,'$.payload')='workerExited'
           AND json_type(event_json,'$.rev')='text'",
            (&task.run_id, task.task_id),
            |r| r.get(0),
        )
        .optional()?;
    observed(conn, task, category, rev.as_deref())
}

// A reservation, action payload or human note is not evidence that guidance was dispatched.
const APPLIED: &str = "
    SELECT a.run_id,a.task_id,json_quote(json_extract(p.plan,'$.retry.category')) AS category,
           MIN(a.attempt_id) AS first_retry
    FROM runs r JOIN attempts a USING(run_id) JOIN turn_plans p USING(run_id,attempt_id)
    JOIN outbox_actions o USING(run_id,task_id,attempt_id,action_id)
    WHERE r.repo_root=?1 AND a.role='worker' AND a.status='exited' AND o.status='confirmed'
      AND o.kind='workerTurn' AND json_extract(p.plan,'$.retry.task_id')=a.task_id
    GROUP BY a.run_id,a.task_id,category";

pub(super) fn summary(conn: &Connection, run: &RunRecord) -> Result<Value> {
    let mut report = json!({
        "top_causes": [],
        "promotion_order": ["architecture", "types", "lint", "tests", "prose"],
        "adoption_requires": [
            "Compare the current and candidate rules on the same independent positive and negative cases, excluding derivation and tuning cases.",
            "Record expected judgments and both results. Require more correct judgments, no increase in false completions or false blocks, and no scope or safety violation.",
            "Keep the current rule on a tie or insufficient evidence. Require separate approval before adoption."
        ]
    });
    if !has_table(conn, "failure_history")? {
        return Ok(report);
    }
    let applied = if has_table(conn, "turn_plans")? {
        APPLIED
    } else {
        "SELECT NULL AS run_id,NULL AS task_id,NULL AS category,NULL AS first_retry WHERE 0"
    };
    // Compare only tasks exposed to their own category's guidance, from the first such turn.
    let mut stmt = conn.prepare(&format!(
        "WITH applied AS ({applied}), per_task AS (
            SELECT h.run_id,h.task_id,h.category,MIN(h.id) AS first_id,MAX(h.id) AS last_id,
                   COUNT(*) AS failures,SUM(h.retry) AS retries,first_retry,
                   COUNT(*) FILTER (WHERE h.attempt_id < first_retry) AS prior,
                   COUNT(*) FILTER (WHERE h.attempt_id >= first_retry) AS later
            FROM runs r JOIN failure_history h USING(run_id)
            LEFT JOIN applied USING(run_id,task_id,category)
            WHERE r.repo_root=?1 GROUP BY h.run_id,h.task_id,h.category
        ), ranked AS (
            SELECT category,COUNT(*) AS tasks,SUM(failures) AS total,SUM(retries) AS retries,
                   MIN(first_id) AS first_id,MAX(last_id) AS last_id,
                   COUNT(first_retry) AS exposed,SUM(prior) AS prior,SUM(later) AS later
            FROM per_task GROUP BY category HAVING SUM(failures)>1
        )
        SELECT t.category,t.tasks,t.total,t.retries,f.revision,l.revision,t.exposed,t.prior,t.later
        FROM ranked t JOIN failure_history f ON f.id=t.first_id JOIN failure_history l ON l.id=t.last_id
        ORDER BY t.tasks DESC,t.total DESC,t.category LIMIT 3"
    ))?;
    let mut rows = stmt.query([&run.repo_root])?;
    let mut causes = Vec::new();
    while let Some(row) = rows.next()? {
        let category: FailureClass = serde_json::from_str(row.get_ref(0)?.as_str()?)
            .map_err(|_| anyhow::anyhow!("Invalid failure history category"))?;
        let tasks: i64 = row.get(1)?;
        let failures: i64 = row.get(2)?;
        let exposed: i64 = row.get(6)?;
        let rule = if exposed == 0 {
            Value::Null
        } else {
            json!({
                "rule": "managed_retry_guidance", "guidance": category.guidance(), "tasks": exposed,
                "before": row.get::<_,i64>(7)?, "after": row.get::<_,i64>(8)?,
            })
        };
        causes.push(json!({
            "category": category, "distinct_tasks": tasks, "failures": failures,
            "retries": row.get::<_,i64>(3)?,
            "first_revision": row.get::<_,Option<String>>(4)?.as_deref().and_then(revision),
            "last_revision": row.get::<_,Option<String>>(5)?.as_deref().and_then(revision),
            "applied_retry_rule": rule,
            "proposal": if tasks > 1 { proposal(category, tasks, failures) } else { Value::Null },
        }));
    }
    report["top_causes"] = causes.into();
    Ok(report)
}

// Controls describe the required held-out cases, not observed comparison results.
fn proposal(category: FailureClass, tasks: i64, failures: i64) -> Value {
    use FailureClass::*;
    let (rung, target, positive, negative) = match category {
        Compile => (
            "architecture",
            "Gate downstream checks on compilation of affected targets",
            "broken dependent caller",
            "compatible caller",
        ),
        Regression => (
            "tests",
            "Pin the observed behavior in a regression case before repair",
            "reproduced assertion failure",
            "last verified behavior",
        ),
        EmptyFilter => (
            "architecture",
            "Reject test selections with no executed required cases",
            "filter matches nothing",
            "all required cases executed",
        ),
        Criteria => (
            "architecture",
            "Bind protected criteria to the approved baseline",
            "lowered threshold without approval",
            "unchanged threshold",
        ),
        Dependency => (
            "architecture",
            "Restrict dependencies to the approved interface",
            "prohibited direct import",
            "allowed interface import",
        ),
        Scope => (
            "architecture",
            "Restrict writes to the approved path set",
            "write outside scope",
            "write within scope",
        ),
        ContextGap => (
            "architecture",
            "Require task-bound evidence before context-dependent edits",
            "required fact unavailable",
            "verified task-bound fact supplied",
        ),
        FinalCheck42 => (
            "tests",
            "Exercise the approved final target together with its regression gates",
            "missed final target",
            "target met with regression gates passing",
        ),
        Worker => (
            "types",
            "Require a reported worker outcome before verification",
            "exit without a report",
            "matching successful report",
        ),
        Disk => (
            "architecture",
            "Bind verification to stable snapshots passing diff checks",
            "worktree changes during checks",
            "stable candidate passing diff checks",
        ),
        // Missing evidence or an unclassified check alone does not identify a correction.
        MissingEvidence | Check => return Value::Null,
    };
    json!({
        "status":"proposed", "rung":rung, "target_rule":target,
        "evidence":{"category":category, "distinct_tasks":tasks, "failures":failures},
        "comparison":"required", "positive_control":positive, "negative_control":negative
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::RoleBinding;
    use crate::models::{ActionKind, DeliveryOptions, DeliveryOutcome, TaskSpec};
    use crate::store::{testing, StateStore};
    use crate::strategy::TurnPlan;
    use std::path::Path;

    const FIRST: &str = "1111111111111111111111111111111111111111:0123456789abcdef";
    const LAST: &str = "2222222222222222222222222222222222222222:fedcba9876543210";

    fn create(store: &StateStore, repo: &Path, id: &str) -> Result<RunRecord> {
        let tasks = [1, 2, 3].map(|task_id| TaskSpec {
            task_id,
            title: "private title".into(),
            spec: "private instructions".into(),
            allowed_paths: vec![],
            dod_commands: vec![],
            verification: None,
            depends_on: vec![],
        });
        store.create_run(id, repo, repo, FIRST, &tasks, 10, 0.0, "manager", None)
    }

    fn history(store: &StateStore, run: &RunRecord) -> Result<Value> {
        let (_, mut metrics) = store.execution_metrics(run, &[], &[], &[])?;
        Ok(metrics["failure_history"].take())
    }

    #[test]
    fn blocked_decisions_are_counted_once_without_charging_retries() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let repo = tmp.path().join("repo");
        std::fs::create_dir(&repo)?;
        let store = StateStore::new(&tmp.path().join("state"), &[&repo])?;
        let run = create(&store, &repo, "held")?;
        for (i, permission) in ["missing_evidence", "write_outside_allowed_paths"]
            .iter()
            .enumerate()
        {
            let tid = i as i64 + 1;
            for n in 1..=2 {
                for _ in 0..2 {
                    store.receive_delivery_and_schedule(
                        "held",
                        1,
                        tid * 10 + n,
                        tid,
                        DeliveryOutcome::PermissionDenied,
                        DeliveryOptions {
                            role: "worker",
                            attempt_id: Some(0),
                            permission_request: Some(json!({"requested_permission":permission})),
                            ..Default::default()
                        },
                    )?;
                }
                let d = &store.list_decisions("held", true)?[0];
                store.resolve_decision("held", tid, d.decision_id, true, "retry")?;
            }
            assert_eq!(store.get_task("held", tid)?.consecutive_failures, 0);
        }
        let summary = history(&store, &run)?;
        let causes = summary["top_causes"].as_array().unwrap();
        assert_eq!(causes.len(), 2);
        for cause in causes {
            assert_eq!(cause["failures"], 2);
            assert_eq!(cause["retries"], 0);
        }
        Ok(())
    }

    #[test]
    fn denied_retry_uses_the_audited_candidate_not_the_prior_report() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let repo = tmp.path().join("repo");
        std::fs::create_dir(&repo)?;
        testing::init_repo(&repo)?;
        let store = StateStore::new(&tmp.path().join("state"), &[&repo])?;
        let id = "denied";
        let run = create(&store, &repo, id)?;
        let prior = testing::report(&store, id, 1)?;
        store.record_check_failure(id, 1, 1, "failure")?;
        for (i, rev) in [Some(LAST), None].into_iter().enumerate() {
            let action = store
                .schedule_action(id, 1, 1, ActionKind::WorkerTurn, None, None)?
                .unwrap();
            let (_, attempt) = store.dispatch_action(
                id,
                1,
                action.action_id,
                "worker",
                "offline",
                "m",
                "high",
                None,
            )?;
            store.reconcile_action(id, 1, action.action_id, Some(true), 0.0)?;
            assert_eq!(
                store.get_task(id, 1)?.reported_rev.as_deref(),
                Some(prior.as_str())
            );
            store.receive_delivery_and_schedule(
                id,
                1,
                501 + i as i64,
                1,
                DeliveryOutcome::PermissionDenied,
                DeliveryOptions {
                    attempt_id: Some(attempt.attempt_id),
                    rev,
                    permission_request: Some(
                        json!({"requested_permission":"write_outside_allowed_paths"}),
                    ),
                    ..Default::default()
                },
            )?;
            let d = &store.list_decisions(id, true)?[0];
            store.resolve_decision(id, 1, d.decision_id, true, "retry")?;
        }
        let summary = history(&store, &run)?;
        let cause = &summary["top_causes"][0];
        assert_eq!(cause["first_revision"], LAST);
        assert_eq!(cause["last_revision"], Value::Null);
        Ok(())
    }

    #[test]
    fn verified_episode_clear_restart_and_duplicate_delivery_preserve_history() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let repo = tmp.path().join("repo");
        let state = tmp.path().join("state");
        std::fs::create_dir(&repo)?;
        testing::init_repo(&repo)?;
        let store = StateStore::new(&state, &[&repo])?;
        let id = "private-run";
        let run = create(&store, &repo, id)?;
        assert_eq!(history(&store, &run)?["top_causes"], json!([]));
        assert!(!has_table(&store.connect()?, "failure_history")?);
        for rev in [FIRST, LAST] {
            let action = store
                .schedule_action(id, 1, 1, ActionKind::WorkerTurn, None, None)?
                .unwrap();
            let (_, attempt) = store.dispatch_action(
                id,
                1,
                action.action_id,
                "worker",
                "offline",
                "m",
                "high",
                None,
            )?;
            store.reconcile_action(id, 1, action.action_id, Some(true), 0.0)?;
            store.receive_worker_exit(
                id,
                1,
                1,
                DeliveryOptions {
                    attempt_id: Some(attempt.attempt_id),
                    rev: Some(rev),
                    reported: false,
                    ..Default::default()
                },
                Some("worker-failed-rc1"),
            )?;
        }
        let before = history(&store, &run)?;
        let cause = &before["top_causes"][0];
        assert_eq!(cause["first_revision"], FIRST);
        assert_eq!(cause["last_revision"], LAST);
        assert_eq!(cause["failures"], 2);
        assert_eq!(cause["retries"], 1);
        assert!(cause["proposal"].is_null());
        testing::report(&store, id, 1)?;
        testing::certify(&store, id, 1, None)?;
        assert_eq!(
            store
                .retry_plan(&store.get_task(id, 1)?)?
                .failures_since_verification,
            0
        );
        drop(store);
        let reopened = StateStore::new(&state, &[&repo])?;
        let restarted = reopened.restart_manager(id, "other")?;
        let (accepted, _) = reopened.receive_delivery_and_schedule(
            id,
            restarted.owner_epoch,
            1,
            1,
            DeliveryOutcome::WorkerExited,
            DeliveryOptions::default(),
        )?;
        assert!(!accepted);
        assert_eq!(history(&reopened, &restarted)?, before);
        Ok(())
    }

    #[test]
    fn ranks_distinct_project_tasks_before_retry_volume_without_private_evidence() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let repo = tmp.path().join("private-repo");
        let other = tmp.path().join("other");
        std::fs::create_dir(&repo)?;
        std::fs::create_dir(&other)?;
        let store = StateStore::new(&tmp.path().join("state"), &[&repo, &other])?;
        let run = create(&store, &repo, "private-run")?;
        create(&store, &repo, "another")?;
        let foreign = create(&store, &other, "foreign")?;
        let fail = |id, task, class| {
            store.record_classified_failure(id, 1, task, "private diagnostic", class, None)
        };
        for id in ["private-run", "another"] {
            fail(id, 1, FailureClass::Compile)?;
            fail(id, 2, FailureClass::Criteria)?;
            fail(id, 3, FailureClass::MissingEvidence)?;
        }
        for _ in 0..3 {
            fail("foreign", 1, FailureClass::Dependency)?;
        }
        create(&store, &repo, "retry")?;
        for _ in 0..3 {
            fail("retry", 1, FailureClass::Regression)?;
        }
        let report = history(&store, &run)?;
        let causes = report["top_causes"].as_array().unwrap();
        assert_eq!(causes.len(), 3);
        assert_eq!(causes[0]["category"], "compile");
        assert_eq!(causes[0]["distinct_tasks"], 2);
        assert_eq!(causes[0]["retries"], 0);
        assert_eq!(causes[1]["category"], "criteria");
        assert_eq!(causes[2]["category"], "missing_evidence");
        assert!(causes[2]["proposal"].is_null());
        assert!(causes[0]["proposal"]["target_rule"].is_string());
        assert_eq!(causes[0]["proposal"]["evidence"]["distinct_tasks"], 2);
        assert_eq!(causes[0]["proposal"]["comparison"], "required");
        assert_ne!(
            causes[0]["proposal"]["positive_control"],
            causes[0]["proposal"]["negative_control"]
        );
        assert!(!report.to_string().contains("private"));
        let outside = history(&store, &foreign)?;
        assert_eq!(outside["top_causes"].as_array().unwrap().len(), 1);
        assert_eq!(outside["top_causes"][0]["category"], "dependency");
        Ok(())
    }

    #[test]
    fn only_confirmed_category_matched_guidance_splits_recurrences() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let repo = tmp.path().join("repo");
        std::fs::create_dir(&repo)?;
        let store = StateStore::new(&tmp.path().join("state"), &[&repo])?;
        let id = "run";
        let run = create(&store, &repo, id)?;
        for tid in [1, 2] {
            store.record_check_failure(id, 1, tid, "git-diff-check")?;
        }
        let task = store.get_task(id, 1)?;
        let mut plan = TurnPlan::select(&task, false);
        plan.adapt(store.retry_plan(&task)?, false);
        let action = store
            .schedule_action(id, 1, 1, ActionKind::WorkerTurn, None, None)?
            .unwrap();
        let binding = RoleBinding {
            harness: "offline".into(),
            model: "m".into(),
            effort: "high".into(),
        };
        let ((_, attempt), ()) =
            store.reserve_action(id, 1, action.action_id, "worker", &binding, None, || Ok(()))?;
        store.record_launch_baseline(&attempt, 1, FIRST, &plan)?;
        assert!(history(&store, &run)?["top_causes"][0]["applied_retry_rule"].is_null());
        store.launch(&attempt, 1, &crate::resources::Permit::default(), || {
            Ok(((), None, None))
        })?;
        store.reconcile_action(id, 1, action.action_id, Some(true), 0.0)?;
        store.receive_worker_exit(
            id,
            1,
            1,
            DeliveryOptions {
                attempt_id: Some(attempt.attempt_id),
                rev: Some("private candidate"),
                reported: true,
                ..Default::default()
            },
            Some("git-diff-check"),
        )?;
        let report = history(&store, &run)?;
        let cause = &report["top_causes"][0];
        assert_eq!(cause["failures"], 3);
        assert!(cause["last_revision"].is_null());
        let applied = &cause["applied_retry_rule"];
        assert_eq!(applied["tasks"], 1);
        assert_eq!(applied["before"], 1);
        assert_eq!(applied["after"], 1);
        assert!(!report.to_string().contains("private"));
        Ok(())
    }
}
