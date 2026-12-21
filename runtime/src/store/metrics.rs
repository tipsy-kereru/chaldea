//! Read-only metrics. Never forward a report, trace payload or harness transcript.
mod history;
use super::{utc_now, StateStore};
use crate::adapters::Execution;
use crate::models::{AttemptRecord, OutboxRecord, OutboxStatus, RunRecord, TaskRecord, TaskStatus};
use anyhow::Result;
use chrono::DateTime;
use serde_json::{json, Value};

fn elapsed_ms(start: &str, end: &str) -> Option<i64> {
    let start = DateTime::parse_from_rfc3339(start).ok()?;
    let end = DateTime::parse_from_rfc3339(end).ok()?;
    (end >= start).then(|| (end - start).num_milliseconds())
}

fn attempt_metrics(
    attempt: &AttemptRecord,
    actions: &[OutboxRecord],
    now: &str,
    usage: &Value,
    cost_usd: Option<f64>,
    cost_complete: bool,
) -> Value {
    // list_outbox is ordered by action ID, not necessarily by dispatch order.
    let action = actions
        .binary_search_by_key(&attempt.action_id, |a| a.action_id)
        .ok()
        .map(|i| &actions[i])
        .filter(|a| a.attempt_id == Some(attempt.attempt_id));
    let status = action.map(|a| a.status);
    let mut outcome = attempt.outcome.as_deref();
    let failure = match status {
        Some(OutboxStatus::Failed) => Some("dispatch_failed"),
        Some(OutboxStatus::ReconcileHold) => Some("reconcile_hold"),
        _ => match outcome {
            Some("succeeded" | "pass") => None,
            Some(
                "rate_limit" | "permission_denied" | "invalid_verdict" | "policy_violation"
                | "context_gap" | "ambiguous" | "failed" | "worker_timeout",
            ) => outcome,
            Some("exited_no_report") if attempt.exit_code.is_some_and(|code| code != 0) => {
                Some("nonzero_exit")
            }
            Some("exited_no_report") => Some("missing_report"),
            Some("requestChanges" | "conditionalPass") => Some("review_changes"),
            Some(_) => {
                outcome = Some("unknown");
                Some("unclassified")
            }
            None => None,
        },
    };
    let end = attempt
        .ended_at
        .as_deref()
        .or_else(|| (attempt.status != "exited").then_some(now));
    json!({
        "attempt_id": attempt.attempt_id, "task_id": attempt.task_id, "action_id": attempt.action_id,
        "role": attempt.role, "harness": attempt.harness, "model": attempt.model,
        "requested_effort": attempt.effort, "status": attempt.status,
        "elapsed_ms": end.and_then(|end| elapsed_ms(&attempt.started_at, end)),
        "outcome": outcome, "failure_category": failure,
        "execution_v1": Execution::from_receipt(&usage["execution_v1"]),
        "usage": {
            "input_tokens": usage["input_tokens"].as_u64(),
            "output_tokens": usage["output_tokens"].as_u64(),
            "cost_usd": cost_usd, "cost_complete": cost_complete,
        },
    })
}

impl StateStore {
    pub(crate) fn execution_metrics(
        &self,
        run: &RunRecord,
        tasks: &[TaskRecord],
        attempts: &[AttemptRecord],
        actions: &[OutboxRecord],
    ) -> Result<(String, Value)> {
        let conn = self.connect()?;
        let now = utc_now();
        let mut open = 0_i64;
        let mut wait_ms = Some(0_i64);
        let mut decisions = conn.prepare(
            "SELECT created_at, resolved_at, status='open' FROM decisions WHERE run_id=?",
        )?;
        let mut rows = decisions.query([&run.run_id])?;
        while let Some(row) = rows.next()? {
            let created: String = row.get(0)?;
            let resolved: Option<String> = row.get(1)?;
            let pending: bool = row.get(2)?;
            open += i64::from(pending);
            // Sum decision waits, not wall time: independent tasks may wait concurrently.
            let end = resolved.as_deref().or(pending.then_some(now.as_str()));
            wait_ms = wait_ms.and_then(|sum| sum.checked_add(elapsed_ms(&created, end?)?));
        }

        // Lease renewals, owner changes, observer attachment and ACKs are not work.
        let mut events = conn.prepare(
            "SELECT e.seq, e.ev, e.created_at, e.actor='human',
                    COALESCE(json_extract(e.event_json,'$.taskId'), a.task_id),
                    json_extract(e.event_json,'$.reported')
             FROM trace_events e LEFT JOIN outbox_actions a
               ON a.run_id=e.run_id AND a.action_id=json_extract(e.event_json,'$.actionId')
             WHERE e.run_id=? AND e.ev IN ('scheduleAction','dispatchAction','reconcileAction',
               'writeAttempt','receiveDelivery','checkFailed','reviewChanges','completeTask',
               'completeRun','resolveDecision','cancelRun') ORDER BY e.seq",
        )?;
        let mut rows = events.query([&run.run_id])?;
        let mut last = run.created_at.clone();
        let mut interventions = 0_i64;
        let mut steps = Vec::new();
        let mut submitted = std::collections::HashSet::new();
        let mut rework = std::collections::HashSet::new();
        let mut latest_report = std::collections::HashSet::new();
        while let Some(row) = rows.next()? {
            let at: String = row.get(2)?;
            let event = row.get_ref(1)?.as_str()?;
            let task_id = row.get::<_, Option<i64>>(4)?;
            if let Some(tid) = task_id {
                match event {
                    "receiveDelivery" => match row.get::<_, Option<bool>>(5)? {
                        Some(true) => {
                            submitted.insert(tid);
                            latest_report.insert(tid);
                        }
                        Some(false) => {
                            latest_report.remove(&tid);
                        }
                        None => {}
                    },
                    "checkFailed" | "reviewChanges" if latest_report.contains(&tid) => {
                        rework.insert(tid);
                    }
                    _ => {}
                }
            }
            interventions += i64::from(row.get::<_, bool>(3)?);
            steps.push(json!({
                "seq": row.get::<_, i64>(0)?, "event": event,
                "task_id": task_id, "at": at,
                "since_previous_ms": elapsed_ms(&last, &at),
            }));
            last = at;
        }
        let mut metrics = json!({
            "user_interventions": interventions, "open_decision_count": open,
            "decision_wait_ms": wait_ms,
        });
        metrics["steps"] = steps.into();
        metrics["failure_history"] = super::failure_history::summary(&conn, run)?;
        let mut plans = Vec::new();
        // list_attempts captured an ordered prefix, possibly before a concurrent dispatch.
        if !attempts.is_empty() && super::has_table(&conn, "turn_plans")? {
            let mut stmt = conn.prepare(
                "SELECT attempt_id,plan FROM turn_plans WHERE run_id=? AND attempt_id<=? ORDER BY attempt_id",
            )?;
            let mut rows = stmt.query((&run.run_id, attempts.last().unwrap().attempt_id))?;
            while let Some(row) = rows.next()? {
                let plan: Value = serde_json::from_str(row.get_ref(1)?.as_str()?)?;
                plans.push(json!({"attempt_id": row.get::<_, i64>(0)?, "plan": plan}));
            }
        }
        metrics["turn_plans"] = plans.into();
        let mut usage = std::collections::HashMap::<i64, Value>::new();
        if super::has_table(&conn, "turn_receipts")? {
            let mut query =
                conn.prepare("SELECT action_id,usage FROM turn_receipts WHERE run_id=?")?;
            let mut rows = query.query([&run.run_id])?;
            while let Some(row) = rows.next()? {
                usage.insert(
                    row.get(0)?,
                    serde_json::from_str(&row.get::<_, String>(1)?)?,
                );
            }
        }
        let done = tasks
            .iter()
            .filter(|task| task.status == TaskStatus::Done)
            .count();
        let mut priced = 0;
        let mut cost = None;
        metrics["attempts"] = attempts
            .iter()
            .map(|attempt| {
                let usage = usage.get(&attempt.action_id).unwrap_or(&Value::Null);
                let usd = usage["cost_usd"].as_f64().filter(|v| *v >= 0.0);
                // Only terminal snapshots establish full coverage without an attestation.
                let complete = usd.is_some()
                    && usage.get("cost_complete").map_or_else(
                        || matches!(attempt.harness.as_str(), "claude" | "codex" | "agy"),
                        |flag| flag == true,
                    );
                if let Some(value) = usd {
                    *cost.get_or_insert(0.0) += value;
                    priced += usize::from(complete);
                }
                attempt_metrics(attempt, actions, &now, usage, usd, complete)
            })
            .collect();
        // No reference defect set exists in ordinary runs. Findings are not ground truth.
        metrics["quality"] = json!({
            "tasks": tasks.len(), "completed": done,
            "completion_rate": (!tasks.is_empty()).then(|| done as f64 / tasks.len() as f64),
            "submitted": submitted.len(), "rework_required": rework.len(),
            "rework_rate": (!submitted.is_empty()).then(|| rework.len() as f64 / submitted.len() as f64),
            "defect_detection_rate": null,
            "attempts": attempts.len(), "priced_attempts": priced,
            "cost_coverage": (!attempts.is_empty()).then(|| priced as f64 / attempts.len() as f64),
            "observed_cost_usd": cost,
            "cost_usd": cost.filter(|_| priced == attempts.len())
        });
        Ok((last, metrics))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ActionKind, DeliveryOptions, DeliveryOutcome, TaskSpec};
    use crate::orca_bridge::observe_run_snapshot;

    #[test]
    fn status_distinguishes_progress_usage_and_human_wait_from_liveness() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let repo = tmp.path().join("repo");
        std::fs::create_dir(&repo)?;
        let store = StateStore::new(&tmp.path().join("state"), &[&repo])?;
        let task = TaskSpec {
            task_id: 1,
            title: "Adjust timing".into(),
            spec: "private task text".into(),
            allowed_paths: vec![],
            dod_commands: vec![],
            verification: None,
            depends_on: vec![],
        };
        let id = "timing";
        let run = store.create_run(id, &repo, &repo, "base", &[task], 4, 0.0, "mgr", None)?;
        let snapshot = || observe_run_snapshot(&store, id, false, None);
        store.heartbeat(id, 1)?;
        store.set_orca_attached(id, true)?;
        let idle = snapshot()?;
        assert_eq!(idle["last_progress_at"], run.created_at);
        assert_eq!(
            idle["lease_heartbeat_at"],
            store.get_run(id)?.lease_heartbeat_at
        );
        assert_eq!(idle["metrics"]["steps"], json!([]));
        let quality = &idle["metrics"]["quality"];
        assert_eq!(quality["tasks"], 1);
        assert_eq!(quality["completion_rate"], 0.0);
        assert!(quality["cost_usd"].is_null() && quality["defect_detection_rate"].is_null());
        assert_eq!(idle["metrics"]["decision_wait_ms"], 0);

        let action = store
            .schedule_action(id, 1, 1, ActionKind::WorkerTurn, None, None)?
            .unwrap();
        let (_, attempt) = store.dispatch_action(
            id,
            1,
            action.action_id,
            "worker",
            "codex",
            "model",
            "high",
            None,
        )?;
        let active = snapshot()?;
        let current = &active["metrics"]["attempts"][0];
        assert_eq!(current["requested_effort"], "high");
        assert_eq!(current["failure_category"], Value::Null);
        assert!(current["execution_v1"].is_null());
        assert_eq!(
            current["usage"],
            json!({"input_tokens":null,"output_tokens":null,"cost_usd":null,"cost_complete":false})
        );
        assert_eq!(active["metrics"]["steps"][1]["task_id"], 1);
        store.settle(
            id,
            1,
            action.action_id,
            Some(true),
            0.125,
            Some(&crate::adapters::TurnResult {
                input_tokens: Some(0),
                output_tokens: Some(42),
                observed_cost_usd: Some(0.125),
                execution: Some(crate::adapters::Execution {
                    write_policy: crate::adapters::WritePolicy::PostAudit,
                    log: crate::adapters::EventLog {
                        events: vec![
                            crate::adapters::Event::ToolDenied(crate::adapters::Tool::Write),
                            crate::adapters::Event::TurnFailed,
                        ],
                        dropped: 0,
                    },
                }),
                ..Default::default()
            }),
        )?;
        store.receive_delivery_and_schedule(
            id,
            1,
            1,
            1,
            DeliveryOutcome::PermissionDenied,
            DeliveryOptions {
                attempt_id: Some(attempt.attempt_id),
                ..Default::default()
            },
        )?;
        let blocked = snapshot()?;
        assert_eq!(blocked["metrics"]["open_decision_count"], 1);
        assert_eq!(blocked["metrics"]["quality"]["cost_usd"], 0.125);
        assert!(blocked["metrics"]["quality"]["rework_rate"].is_null());
        assert_eq!(blocked["metrics"]["user_interventions"], 0);
        store.resolve_decision(
            id,
            1,
            blocked["open_decisions"][0]["decision_id"]
                .as_i64()
                .unwrap(),
            true,
            "private note",
        )?;
        let conn = store.connect()?;
        conn.execute_batch(
            r#"UPDATE attempts SET started_at='2026-01-01T00:00:00Z',ended_at='2026-01-01T00:00:01.250Z';
               UPDATE outbox_actions SET payload_json='{"usage":{"input_tokens":880,"text":"private output"},"launchRev":"legacy","findings":["note"]}';
               UPDATE decisions SET created_at='2026-01-01T00:00:01Z',resolved_at='2026-01-01T00:00:04Z';
               UPDATE trace_events SET created_at='2026-01-01T00:00:01Z' WHERE ev='receiveDelivery';
               UPDATE trace_events SET created_at='2026-01-01T00:00:04Z' WHERE ev='resolveDecision';"#,
        )?;
        store.heartbeat(id, 1)?;
        let done = snapshot()?;
        let metrics = &done["metrics"];
        let past = &metrics["attempts"][0];
        assert_eq!(past["elapsed_ms"], 1250);
        assert_eq!(
            past["execution_v1"],
            json!({
                "write_policy":"post_audit", "events":[{"kind":"tool.denied","tool":"write"},{"kind":"turn.failed"}], "dropped":0
            })
        );
        assert_eq!(past["failure_category"], "permission_denied");
        assert_eq!(
            past["usage"],
            json!({"input_tokens":0,"output_tokens":42,"cost_usd":0.125,"cost_complete":true})
        );
        assert_eq!(metrics["user_interventions"], 1);
        assert_eq!(metrics["open_decision_count"], 0);
        assert_eq!(metrics["decision_wait_ms"], 3000);
        let last = metrics["steps"].as_array().unwrap().last().unwrap();
        assert_eq!(last["since_previous_ms"], 3000);
        assert_eq!(done["last_progress_at"], "2026-01-01T00:00:04Z");
        assert!(!metrics.to_string().contains("private"));
        conn.execute_batch(r#"UPDATE turn_receipts SET usage='{"execution_v1":{"write_policy":"post_audit","events":[{"kind":"private"}],"dropped":0}}';"#)?;
        assert!(snapshot()?["metrics"]["attempts"][0]["execution_v1"].is_null());
        conn.execute_batch("DELETE FROM turn_receipts; UPDATE attempts SET role='reviewer',outcome='requestChanges';")?;
        let task = store.get_task(id, 1)?;
        for rev in [json!(7), json!("legacy"), json!({"nested":0}), Value::Null] {
            conn.execute("UPDATE outbox_actions SET payload_json=json_set(payload_json,'$.launchRev',json(?))", [rev.to_string()])?;
            let legacy = snapshot()?;
            assert_eq!(legacy["review_findings"], json!([]));
            assert!(legacy["metrics"]["attempts"][0]["usage"]["input_tokens"].is_null());
            assert!(legacy["metrics"]["attempts"][0]["execution_v1"].is_null());
            assert!(store.findings(id, Some((&task, "legacy")))?.is_empty());
        }
        for (state, expected) in [
            ("failed", "dispatch_failed"),
            ("reconcileHold", "reconcile_hold"),
        ] {
            conn.execute("UPDATE outbox_actions SET status=?", [state])?;
            assert_eq!(
                snapshot()?["metrics"]["attempts"][0]["failure_category"],
                expected
            );
        }
        Ok(())
    }
}
