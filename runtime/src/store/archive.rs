//! An operator may retire a cancelled writer, never resolve its unknown send.
use super::*;
use crate::disk_gate::{check_allowed_paths, observe_pair};
use crate::process_fence::verify_process_exited;

fn absent(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
        Ok(_) => anyhow::bail!("Outstanding verification or report; inspect before recovery"),
    }
}

impl StateStore {
    pub fn archive_cancelled(
        &self,
        expected: &RunRecord,
        approval: &str,
        recheck: impl FnOnce() -> Result<()>,
    ) -> Result<Value> {
        ensure!(expected.status == RunStatus::Cancelled, "Not cancelled");
        let id = &expected.run_id;
        let _guard = self.manager_lock(id)?;
        let attempts = self.list_attempts(id)?;
        let [a] = attempts.as_slice() else {
            anyhow::bail!("Expected one worker attempt")
        };
        let actions = self.list_outbox(id)?;
        let [held] = actions.as_slice() else {
            anyhow::bail!("Expected one held send")
        };
        ensure!(
            held.status == OutboxStatus::ReconcileHold
                && held.kind == ActionKind::WorkerTurn
                && held.attempt_id == Some(a.attempt_id)
                && held.task_id == a.task_id
                && held.action_id == a.action_id
                && held.external_session_id.is_none()
                && a.role == "worker"
                && a.session_id.is_none(),
            "Not an isolated held worker"
        );
        if expected.active_writer_attempt_id.is_none()
            && expected.active_writer_task_id.is_none()
            && a.status == "exited"
        {
            recheck()?;
            let (receipt, delivery): (String, i64) = self.connect()?.query_row(
                "SELECT receipt,delivery FROM cancelled_archives WHERE run_id=? AND approval=?",
                (id, approval),
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            self.mark_delivery_acked(id, expected.owner_epoch, delivery)?;
            return Ok(serde_json::from_str(&receipt)?);
        }
        ensure!(
            expected.active_writer_attempt_id == Some(a.attempt_id)
                && expected.active_writer_task_id == Some(a.task_id)
                && a.status == "dispatched"
                && a.exit_code.is_none()
                && a.ended_at.is_none()
                && a.outcome.is_none(),
            "Writer identity or result changed"
        );
        let check_exit = || -> Result<()> {
            ensure!(
                a.pid.is_some_and(|p| p > 0)
                    && a.pid_start_time
                        .as_deref()
                        .is_some_and(|s| !s.trim().is_empty())
                    && verify_process_exited(a.pid, a.pid_start_time.as_deref()).confirmed_exited
                    && verify_process_exited(a.pid, None).confirmed_exited,
                "Worker exit not confirmed"
            );
            if let Some(path) = &a.report_path {
                absent(Path::new(path))?;
            }
            absent(&verification_marker(&self.state_dir, expected))
        };
        check_exit()?;
        let work = self.get_task(id, a.task_id)?;
        ensure!(work.status == TaskStatus::Running, "Not a running task");
        let root = Path::new(&expected.worktree_path);
        let (stable, mut before, after) = observe_pair(root, Duration::from_secs(5))?;
        ensure!(
            stable && before.rev_id == after.rev_id,
            "Worktree changed during audit"
        );
        // The original approval required a clean tree. Later commits cannot be attributed to this worker.
        before.head_sha = expected
            .base_rev
            .split_once(':')
            .context("Missing baseline")?
            .0
            .into();
        before.changed_paths.clear();
        before.file_stats.clear();
        let outside = check_allowed_paths(root, &before, &after, &work.allowed_paths, false)?;
        ensure!(
            !outside.iter().any(|p| p == "<git-diff-commit-failed>"),
            "Cannot audit baseline"
        );
        let receipt = json!({"run_id":id,"attempt":a.attempt_id,"action":held.action_id,
            "status":"cancelled","effects":"unknown","held":true,"operator_accepted_unknown":true,
            "baseline":expected.base_rev,"observed":after.rev_id,"outside_scope_unattributed":outside,
            "dirty_paths":after.changed_paths,"archived_at":utc_now()});
        recheck()?;
        let (epoch,delivery) = self.mutate(id, Some(expected.owner_epoch), |conn, run| {
            ensure!(&run == expected && task(conn,id,a.task_id)? == work
                && action(conn,id,a.action_id)? == *held
                && conn.query_row("SELECT * FROM attempts WHERE run_id=? AND attempt_id=?",(id,a.attempt_id),attempt_row)? == *a
                && conn.prepare("SELECT 1 FROM workflow_runs WHERE run_id=? AND approval_sha256=?
                    AND (SELECT count(*) FROM attempts WHERE run_id=?1)=1
                    AND (SELECT count(*) FROM outbox_actions WHERE run_id=?1)=1
                    AND NOT EXISTS(SELECT 1 FROM decisions WHERE run_id=?1 AND status='open')")?.exists((id,approval))?,
                "Recovery inputs changed or decision pending");
            require_sessions(conn,id,true)?;
            check_exit()?;
            let fenced = conn.query_row("UPDATE runs SET owner_epoch=owner_epoch+1,owner_id=?,lease_heartbeat_at=? WHERE run_id=? RETURNING *",
                (format!("pid-{}",std::process::id()),utc_now(),id),run_row)?;
            trace(conn,&fenced,"manager","managerRestart",json!({}))?;
            let epoch = fenced.owner_epoch;
            let (delivery, _) = Self::receive_new(conn, fenced, a.task_id, DeliveryOutcome::WorkerExited,
                DeliveryOptions { attempt_id:Some(a.attempt_id), rev:Some(&after.rev_id), ..Default::default() })?;
            conn.execute_batch("CREATE TABLE IF NOT EXISTS cancelled_archives(
                run_id TEXT PRIMARY KEY REFERENCES runs(run_id), approval TEXT NOT NULL,
                receipt TEXT NOT NULL, delivery INTEGER NOT NULL)")?;
            conn.execute("INSERT INTO cancelled_archives VALUES(?,?,?,?)",(id,approval,receipt.to_string(),delivery))?;
            Ok((epoch,delivery))
        })?;
        self.mark_delivery_acked(id, epoch, delivery)?;
        Ok(receipt)
    }
}
