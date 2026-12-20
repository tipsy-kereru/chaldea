//! Only fixed categories and instructions cross the boundary from DoD output to a worker.
use super::*;
use crate::disk_gate::DodResult;

#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FailureClass {
    Compile,
    Regression,
    EmptyFilter,
    Criteria,
    Dependency,
    MissingEvidence,
    Scope,
    ContextGap,
    FinalCheck42,
    Worker,
    Disk,
    Check,
}

impl FailureClass {
    pub(super) fn from_signature(sig: &str) -> Self {
        match sig {
            "context-gap" => Self::ContextGap,
            "empty-selection" => Self::EmptyFilter,
            "regression" => Self::Regression,
            "protected-criteria" => Self::Criteria,
            "dependency-boundary" => Self::Dependency,
            "missing-evidence" | "required-skip" | "unknown-exit" => Self::MissingEvidence,
            "write_outside_allowed_paths" => Self::Scope,
            "git-diff-check"
            | "unstable-disk-observation"
            | "dod-mutated-worktree"
            | "dod-audit-failed" => Self::Disk,
            s if s.starts_with("worker-failed-rc") => Self::Worker,
            _ => Self::Check,
        }
    }

    pub(crate) fn from_dod(dod: &DodResult) -> Self {
        let Some(failed) = dod.results.last().filter(|r| r.exit_code != 0) else {
            return Self::from_signature(dod.failure_sig.as_deref().unwrap_or_default());
        };
        let contains = |s: &str| failed.stderr.contains(s) || failed.stdout.contains(s);
        let arg = |names: &[&str]| failed.command.iter().any(|s| names.contains(&s.as_str()));
        if contains("error[E") || contains("could not compile") || contains("error TS") {
            Self::Compile
        } else if contains("test result: FAILED")
            || contains("AssertionError")
            || contains("assertion failed")
            || crate::verification::test_command(&failed.command)
        {
            Self::Regression
        } else if arg(&["build", "check", "rustc", "tsc"]) {
            Self::Compile
        } else {
            Self::Check
        }
    }

    pub(crate) fn guidance(self) -> &'static str {
        match self {
            Self::Compile => "Check the first compiler diagnostic and affected callers before editing.",
            Self::Regression => "Compare the failing assertion and changed behavior with the last passing baseline. Do not weaken tests.",
            Self::ContextGap => "Read only the missing approved source and evidence needed for this task. If still ambiguous, stop for clarification.",
            Self::Worker => "Reconcile partial edits with the assignment and recover the missing report from verified work only.",
            Self::Disk => "Check the candidate diff and identify unexpected changes or unstable observations before editing.",
            Self::Check => "Inspect the failing required check and its inputs. Do not change the acceptance criteria.",
            Self::EmptyFilter => "Check discovery and the approved test filter. Restore missing test IDs; do not change the filter.",
            Self::Criteria => "Restore protected criteria and existing exceptions. Do not relax thresholds or remove checks.",
            Self::Dependency => "Remove the prohibited dependency and use the approved interface.",
            Self::Scope => "Reconcile edits with the allowed scope. Do not overwrite unrelated work.",
            Self::MissingEvidence => "Recover required execution evidence; never infer success from an exit code.",
            Self::FinalCheck42 => "Inspect the final target and its inputs. Preserve the approved metric and regression gates.",
        }
    }
}

#[derive(serde::Serialize)]
pub(crate) struct RetryPlan {
    task_id: i64,
    pub category: FailureClass,
    pub failures_since_verification: i64,
    pub change_approach: bool,
    pub escalated: bool,
}

pub(super) fn escalates(same: i64, total: i64) -> bool {
    same >= MAX_CONSECUTIVE_FAILURES || total >= 5
}

pub(super) fn note(conn: &Connection, task: &TaskRecord, category: FailureClass) -> Result<i64> {
    super::failure_history::note(conn, task, category)?;
    forget_location(conn, &task.run_id, task.task_id)?;
    conn.execute_batch("CREATE TABLE IF NOT EXISTS retry_episode(
        run_id TEXT NOT NULL, task_id INTEGER NOT NULL, failures INTEGER NOT NULL, category TEXT NOT NULL,
        PRIMARY KEY(run_id,task_id), FOREIGN KEY(run_id,task_id) REFERENCES tasks(run_id,task_id))")?;
    // Existing databases only recorded the current streak. Carry it into the first episode.
    Ok(conn.query_row("INSERT INTO retry_episode(run_id,task_id,failures,category) VALUES(?,?,?,?)
        ON CONFLICT(run_id,task_id) DO UPDATE SET failures=failures+1,category=excluded.category RETURNING failures",
        (&task.run_id, task.task_id, task.consecutive_failures + 1, serde_json::to_string(&category)?), |r| r.get(0))?)
}

pub(super) fn clear(conn: &Connection, id: &str, tid: i64) -> Result<()> {
    forget_location(conn, id, tid)?;
    if has_table(conn, "retry_episode")? {
        conn.execute(
            "DELETE FROM retry_episode WHERE run_id=? AND task_id=?",
            (id, tid),
        )?;
    }
    Ok(())
}

pub(super) fn episode(conn: &Connection, task: &TaskRecord) -> Result<RetryPlan> {
    let same = task.consecutive_failures;
    let mut total = same;
    let mut category =
        FailureClass::from_signature(task.last_failure_sig.as_deref().unwrap_or_default());
    if has_table(conn, "retry_episode")? {
        if let Some((n, raw)) = conn
            .query_row(
                "SELECT failures,category FROM retry_episode WHERE run_id=? AND task_id=?",
                (&task.run_id, task.task_id),
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?
        {
            total = n;
            category = serde_json::from_str(&raw)?;
        }
    }
    Ok(RetryPlan {
        task_id: task.task_id,
        category,
        failures_since_verification: total,
        change_approach: same >= 2 || total >= 3,
        escalated: escalates(same, total),
    })
}

impl StateStore {
    pub(crate) fn retry_plan(&self, task: &TaskRecord) -> Result<RetryPlan> {
        episode(&self.connect()?, task)
    }
}

fn forget_location(conn: &Connection, id: &str, tid: i64) -> Result<()> {
    if has_table(conn, "retry_locations")? {
        conn.execute(
            "DELETE FROM retry_locations WHERE run_id=? AND task_id=?",
            (id, tid),
        )?;
    }
    Ok(())
}

pub(super) fn save_location(
    conn: &Connection,
    run: &RunRecord,
    task: &TaskRecord,
    command: &crate::disk_gate::CommandRunResult,
) -> Result<()> {
    let Some(rev) = &task.reported_rev else {
        return Ok(());
    };
    let Some(location) = crate::rework::diagnostic(
        task,
        Path::new(&run.worktree_path),
        &command.stderr,
        &command.stdout,
    ) else {
        return Ok(());
    };
    conn.execute_batch("CREATE TABLE IF NOT EXISTS retry_locations(
        run_id TEXT NOT NULL, task_id INTEGER NOT NULL, revision TEXT NOT NULL, location TEXT NOT NULL,
        PRIMARY KEY(run_id,task_id), FOREIGN KEY(run_id,task_id) REFERENCES tasks(run_id,task_id) ON DELETE CASCADE)")?;
    conn.execute(
        "INSERT INTO retry_locations VALUES(?,?,?,?)",
        (
            &task.run_id,
            task.task_id,
            rev,
            serde_json::to_string(&location)?,
        ),
    )?;
    Ok(())
}

impl StateStore {
    pub(crate) fn diagnostic_location(
        &self,
        task: &TaskRecord,
        rev: &str,
    ) -> Result<Option<Value>> {
        let conn = self.connect()?;
        if task.reported_rev.as_deref() != Some(rev) || !has_table(&conn, "retry_locations")? {
            return Ok(None);
        }
        let raw: Option<String> = conn
            .query_row(
                "SELECT location FROM retry_locations WHERE run_id=? AND task_id=? AND revision=?",
                (&task.run_id, task.task_id, rev),
                |row| row.get(0),
            )
            .optional()?;
        let Some(raw) = raw else { return Ok(None) };
        let location: crate::rework::Diagnostic = serde_json::from_str(&raw)?;
        let run = run(&conn, &task.run_id)?;
        if !location.allowed(task, Path::new(&run.worktree_path)) {
            return Ok(None);
        }
        Ok(Some(serde_json::to_value(location)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disk_gate::CommandRunResult;

    #[test]
    fn compile_diagnostic_takes_priority_over_test_invocation() {
        for (diagnostic, class) in [
            ("error[E0308]: mismatched types", FailureClass::Compile),
            ("test result: FAILED", FailureClass::Regression),
        ] {
            let dod = DodResult {
                passed: false,
                failure_sig: Some("opaque".into()),
                results: vec![CommandRunResult {
                    command: vec!["cargo".into(), "test".into()],
                    cwd: String::new(),
                    exit_code: 101,
                    stdout: String::new(),
                    stderr: diagnostic.into(),
                    counts: None,
                }],
            };
            assert_eq!(FailureClass::from_dod(&dod), class);
        }
    }
}
