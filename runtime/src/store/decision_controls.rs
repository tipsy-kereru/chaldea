//! Older decisions stored untrusted tool names in the same column as manager actions.
//! Never infer a privileged transition from a historical display label alone.
use super::*;
use crate::adapters::RuntimePolicy;

fn primary_exhausted(policy: &RuntimePolicy, attempt: &AttemptRecord) -> bool {
    let (primary, fallback) = if attempt.role == "reviewer" {
        (&policy.reviewer, policy.reviewer_fallback.as_ref())
    } else {
        (&policy.worker, policy.worker_fallback.as_ref())
    };
    primary.harness == attempt.harness
        && primary.model == attempt.model
        && primary.effort == attempt.effort
        && fallback.is_some_and(|f| f.harness != primary.harness || f.model != primary.model)
}

// Pre-receipt managers released a rate-limited attempt before opening its decision.
// On upgrade, an unexplained last quota exit is not evidence that quota returned.
pub(super) fn hold_legacy_rate_stops(
    conn: &Connection,
    run: &RunRecord,
    policy: Option<&RuntimePolicy>,
    deliveries: &mut Vec<i64>,
) -> Result<()> {
    let id = &run.run_id;
    let mut stmt=conn.prepare("SELECT a.*,CASE WHEN a.role='reviewer' THEN t.reviewer_fallback_active ELSE t.worker_fallback_active END AS armed
        FROM attempts a JOIN tasks t USING(run_id,task_id)
        WHERE a.run_id=? AND a.status='exited' AND a.outcome='rate_limit' AND t.status IN ('verified','ready')
        AND NOT EXISTS(SELECT 1 FROM attempts n WHERE n.run_id=a.run_id AND n.task_id=a.task_id AND n.attempt_id>a.attempt_id)
        AND NOT EXISTS(SELECT 1 FROM decisions d WHERE d.run_id=a.run_id AND d.task_id=a.task_id AND d.role=a.role
            AND d.status='approved' AND d.requested_permission IN ('rate_limit_recovery','legacy_fallback_recovery') AND d.created_at>=a.ended_at)
        ORDER BY a.task_id")?;
    let pending = stmt
        .query_map([id], |r| Ok((attempt_row(r)?, r.get::<_, bool>("armed")?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (attempt, armed) in pending {
        let tid = attempt.task_id;
        if has_table(conn,"turn_receipts")? && conn.prepare("SELECT 1 FROM turn_receipts WHERE run_id=? AND action_id=? AND json_type(usage,'$.rate_reset_at') IS NOT NULL")?.exists((id,attempt.action_id))? {continue;}
        // The legacy flag survives exhaustion of the fallback itself. Only a distinct,
        // authorized replacement for the recorded primary may run without confirmation.
        if armed && policy.is_some_and(|p| primary_exhausted(p, &attempt)) {
            continue;
        }
        let (permission, reason) = if armed {
            ("legacy_fallback_recovery","Verify quota for the selected fallback. Approval resumes that fallback only, not the primary.")
        } else {
            (
                "rate_limit_recovery",
                "Verify primary quota before approving a retry of this legacy turn.",
            )
        };
        let (did, _) = StateStore::receive_new(
            conn,
            run.clone(),
            tid,
            DeliveryOutcome::PermissionDenied,
            DeliveryOptions {
                attempt_id: Some(0),
                role: &attempt.role,
                permission_request: Some(
                    json!({"requested_permission":permission,"target":format!("task:{tid}"),"reason":reason}),
                ),
                ..Default::default()
            },
        )?;
        deliveries.push(did);
    }
    Ok(())
}

pub(super) fn record(
    conn: &Connection,
    id: &str,
    tid: i64,
    permission: &str,
    options: &DeliveryOptions<'_>,
) -> Result<()> {
    let effect = match permission {
        "read_only_violation" | "candidate_changed" => Some("invalidate"),
        "rate_limit_recovery" => Some("reset_fallback"),
        "worker_timeout" => {
            ensure!(
                options.role == "worker"
                    && conn
                        .prepare(
                            "SELECT 1 FROM attempts a JOIN outbox_actions o USING(run_id,action_id)
                 WHERE a.run_id=? AND a.task_id=? AND a.attempt_id=? AND a.role='worker'
                 AND a.status='dispatched' AND a.outcome='worker_timeout' AND o.status='confirmed'"
                        )?
                        .exists((id, tid, options.attempt_id))?,
                "Untrusted worker checkpoint"
            );
            Some("resume_worker")
        }
        _ => None,
    };
    let mut next = None;
    if matches!(
        permission,
        "read_only_violation" | "write_outside_allowed_paths"
    ) && options.attempt_id.is_some_and(|n| n > 0)
    {
        // Read the settled stop before the audit receipt replaces the attempt outcome.
        let (pending, action, confirmed): (Option<String>, i64, bool) = conn.query_row(
            "SELECT a.outcome,a.action_id,o.status='confirmed' FROM attempts a JOIN outbox_actions o USING(run_id,action_id)
             WHERE a.run_id=? AND a.task_id=? AND a.attempt_id=? AND a.role=?",
            (id,tid,options.attempt_id,options.role), |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
        next = match pending.as_deref() {
            Some("rate_limit") => {
                let wake = if !options.activate_fallback && waits::deadline(conn, id)?.is_some() {
                    rate_reset(conn, id, action)?
                } else {
                    None
                };
                if options.activate_fallback || wake.is_some() {
                    apply_rate(
                        conn,
                        id,
                        tid,
                        options.role,
                        options.activate_fallback,
                        wake.as_deref(),
                    )?;
                    None
                } else {
                    Some("rate_limit_recovery")
                }
            }
            Some("ambiguous") => Some("clarify_task"),
            Some("permission_denied" | "session_conflict") => Some("worker_policy_recovery"),
            None | Some("pending_report")
                if confirmed
                    && options.role == "worker"
                    && options
                        .permission_request
                        .as_ref()
                        .is_some_and(|r| r["missing_worker_result"] == true) =>
            {
                Some("worker_result_recovery")
            }
            _ => None,
        };
    }
    if effect.is_some() || next.is_some() {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS decision_controls(
            decision_id INTEGER PRIMARY KEY REFERENCES decisions(decision_id) ON DELETE CASCADE,
            effect TEXT, follow_up TEXT)",
        )?;
        conn.execute(
            "INSERT INTO decision_controls(decision_id,effect,follow_up)
            SELECT decision_id,?,? FROM decisions WHERE run_id=? AND task_id=? AND status='open'",
            (effect, next, id, tid),
        )?;
    }
    Ok(())
}

pub(super) fn checkpoint(
    conn: &Connection,
    attempt: &AttemptRecord,
) -> Result<Option<(i64, String)>> {
    if attempt.role != "worker" || !has_table(conn, "decision_controls")? {
        return Ok(None);
    }
    Ok(conn
        .query_row(
            "SELECT decision_id,target FROM decisions JOIN decision_controls USING(decision_id)
         WHERE run_id=? AND task_id=? AND status='approved' AND effect='resume_worker'",
            (&attempt.run_id, attempt.task_id),
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

pub(super) fn control(
    conn: &Connection,
    dec: &DecisionRecord,
    task: &TaskRecord,
) -> Result<(Option<String>, Option<String>)> {
    // Escalations already have independent evidence, including in pre-upgrade databases.
    if dec.requested_permission == "new_scope_decision"
        && task.pre_block_status.as_deref() == Some("ready")
        && task.verified_rev.is_none()
        && task.pass_rev.is_none()
    {
        let escalated = match dec.role.as_str() {
            "reviewer" => task.review_round >= MAX_REVIEW_ROUNDS,
            "coordinator" => retry::episode(conn, task)?.escalated,
            _ => false,
        };
        if escalated {
            return Ok((Some("new_scope".into()), None));
        }
    }
    if has_table(conn, "decision_controls")? {
        if let Some(control) = conn
            .query_row(
                "SELECT effect,follow_up FROM decision_controls WHERE decision_id=?",
                [dec.decision_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
        {
            return Ok(control);
        }
    }
    Ok((None, None))
}
