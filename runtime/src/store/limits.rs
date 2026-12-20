//! Run-wide limits. Only creation writes; usage comes from the durable attempt ledger.
use super::*;
use chrono::{DateTime, Datelike, SecondsFormat, TimeDelta, Utc};

#[derive(Default, Copy, Clone, Debug)]
pub struct RunLimits {
    pub deadline_secs: Option<i64>,
    pub active_secs: Option<i64>,
    pub worker_timeout_secs: Option<i64>,
    pub worker_max_time_secs: Option<i64>,
    pub tokens: Option<i64>,
    pub retries: Option<i64>,
}

impl RunLimits {
    pub fn worker_window(&self) -> Result<Option<(i64, i64)>> {
        let Some(interval) = self.worker_timeout_secs else {
            ensure!(
                self.worker_max_time_secs.is_none(),
                "worker_max_time requires worker_timeout"
            );
            return Ok(None);
        };
        let cap = self.worker_max_time_secs.unwrap_or(interval);
        ensure!(
            interval > 0
                && interval <= cap
                && cap <= 365 * 86400
                && self.deadline_secs.is_none_or(|d| cap <= d)
                && self.active_secs.is_none_or(|a| cap <= a),
            "Require 0 < worker_timeout <= worker_max_time within the deadline and active budget"
        );
        Ok(Some((interval, cap)))
    }
}

fn configured_window(conn: &Connection, id: &str) -> Result<Option<(i64, i64)>> {
    if !has_table(conn, "worker_limits")? {
        return Ok(None);
    }
    Ok(conn
        .query_row(
            "SELECT interval_secs,cap_secs FROM worker_limits WHERE run_id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

pub(super) fn persist(conn: &Connection, run: &RunRecord, limits: RunLimits) -> Result<()> {
    let values = [
        limits.deadline_secs,
        limits.active_secs,
        limits.tokens,
        limits.retries,
    ];
    if let Some((interval, cap)) = limits.worker_window()? {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS worker_limits(
            run_id TEXT PRIMARY KEY REFERENCES runs(run_id) ON DELETE CASCADE,
            interval_secs INTEGER NOT NULL CHECK(interval_secs>0),
            cap_secs INTEGER NOT NULL CHECK(cap_secs>=interval_secs))",
        )?;
        conn.execute(
            "INSERT INTO worker_limits VALUES(?,?,?)",
            (&run.run_id, interval, cap),
        )?;
    } else if values.iter().all(Option::is_none) {
        return Ok(());
    }
    ensure!(
        values.into_iter().flatten().all(|v| v >= 0),
        InvariantViolationError("Run limits must be non-negative".into())
    );
    let deadline = if let Some(seconds) = limits.deadline_secs {
        let created = run.created_at.parse::<DateTime<Utc>>()?;
        let at = TimeDelta::try_seconds(seconds)
            .and_then(|delta| created.checked_add_signed(delta))
            .filter(|at| at.year() <= 9999)
            .context("Deadline outside RFC3339 range")?;
        Some(at.to_rfc3339_opts(SecondsFormat::Micros, true))
    } else {
        None
    };
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS run_limits(
            run_id TEXT PRIMARY KEY REFERENCES runs(run_id) ON DELETE CASCADE,
            deadline_at TEXT, active_secs INTEGER, tokens INTEGER, retries INTEGER)",
    )?;
    conn.execute(
        "INSERT INTO run_limits(run_id,deadline_at,active_secs,tokens,retries) VALUES (?,?,?,?,?)",
        (
            &run.run_id,
            deadline,
            limits.active_secs,
            limits.tokens,
            limits.retries,
        ),
    )?;
    Ok(())
}

fn active_time(conn: &Connection, id: &str, now: DateTime<Utc>) -> Result<TimeDelta> {
    let mut stmt = conn.prepare(
        "SELECT started_at,ended_at FROM attempts WHERE run_id=?
         AND (ended_at IS NOT NULL OR status!='exited') ORDER BY julianday(started_at),started_at",
    )?;
    let mut rows = stmt.query([id])?;
    // Charge overlapping attempts once, and round only after accumulating fractional seconds.
    let mut through = DateTime::<Utc>::MIN_UTC;
    let mut elapsed = TimeDelta::zero();
    while let Some(row) = rows.next()? {
        let start = row
            .get_ref(0)?
            .as_str()?
            .parse::<DateTime<Utc>>()?
            .max(through);
        let end = row
            .get_ref(1)?
            .as_str_or_null()?
            .map(str::parse)
            .transpose()?
            .unwrap_or(now);
        if end > start {
            elapsed += end - start;
            through = end;
        }
    }
    Ok(elapsed)
}

fn measured_tokens(conn: &Connection, id: &str) -> Result<u64> {
    if !has_table(conn, "turn_receipts")? {
        return Ok(0);
    }
    #[derive(serde::Deserialize)]
    struct Usage {
        input_tokens: Option<u64>,
        output_tokens: Option<u64>,
    }
    let mut stmt = conn.prepare("SELECT usage FROM turn_receipts WHERE run_id=?")?;
    let mut rows = stmt.query([id])?;
    let mut total = 0_u64;
    while let Some(row) = rows.next()? {
        let usage: Usage = serde_json::from_str(row.get_ref(0)?.as_str()?)?;
        total = total
            .saturating_add(usage.input_tokens.unwrap_or(0))
            .saturating_add(usage.output_tokens.unwrap_or(0));
    }
    Ok(total)
}

#[derive(Default, serde::Serialize)]
struct Snapshot {
    deadline_at: Option<String>,
    budget_max_active_secs: Option<i64>,
    worker_timeout_secs: Option<i64>,
    worker_max_time_secs: Option<i64>,
    budget_max_tokens: Option<u64>,
    budget_max_retries: Option<i64>,
    active_secs_used: i64,
    tokens_used: u64,
    retries_used: i64,
    stop_reason: Option<&'static str>,
}

fn snapshot(
    conn: &Connection,
    id: &str,
    next: Option<(i64, &str)>,
    report: bool,
) -> Result<Snapshot> {
    let mut s = Snapshot::default();
    if has_table(conn, "run_limits")? {
        s = conn
            .query_row(
                "SELECT deadline_at,active_secs,tokens,retries FROM run_limits WHERE run_id=?",
                [id],
                |row| {
                    Ok(Snapshot {
                        deadline_at: row.get(0)?,
                        budget_max_active_secs: row.get(1)?,
                        budget_max_tokens: row.get(2)?,
                        budget_max_retries: row.get(3)?,
                        ..Default::default()
                    })
                },
            )
            .optional()?
            .unwrap_or_default();
    }
    if report {
        (s.worker_timeout_secs, s.worker_max_time_secs) = configured_window(conn, id)?.unzip();
    }
    // Admission is on the hot path under the write lock. Skip uncapped ledgers there.
    if report || s.budget_max_active_secs.is_some() {
        s.active_secs_used = active_time(conn, id, Utc::now())?.num_seconds();
    }
    if report || s.budget_max_tokens.is_some() {
        s.tokens_used = measured_tokens(conn, id)?;
    }
    let mut repeat = false;
    if report || (next.is_some() && s.budget_max_retries.is_some()) {
        let (task, role) = next.unzip();
        (s.retries_used, repeat) = conn.query_row(
            "SELECT COALESCE(SUM(n-1),0),COALESCE(MAX(task_id=?2 AND role=?3),0)
             FROM (SELECT task_id,role,COUNT(*) n FROM attempts WHERE run_id=?1 GROUP BY task_id,role)",
            (id, task, role),
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
    }
    let deadline = s
        .deadline_at
        .as_deref()
        .map(str::parse::<DateTime<Utc>>)
        .transpose()?;
    s.stop_reason = if deadline.is_some_and(|at| Utc::now() >= at) {
        Some("deadline_expired")
    } else if s
        .budget_max_active_secs
        .is_some_and(|cap| s.active_secs_used >= cap)
    {
        Some("active_budget_exhausted")
    } else if s.budget_max_tokens.is_some_and(|cap| s.tokens_used >= cap) {
        Some("token_budget_exhausted")
    } else if repeat
        && s.budget_max_retries
            .is_some_and(|cap| s.retries_used >= cap)
    {
        Some("retry_budget_exhausted")
    } else {
        None
    };
    Ok(s)
}

pub(super) fn stop(
    conn: &Connection,
    id: &str,
    next: Option<(i64, &str)>,
) -> Result<Option<&'static str>> {
    Ok(snapshot(conn, id, next, false)?.stop_reason)
}

impl StateStore {
    pub(crate) fn worker_timing(&self, id: &str) -> Result<Option<(Duration, Duration, Duration)>> {
        let conn = self.connect()?;
        let Some((interval, cap)) = configured_window(&conn, id)? else {
            return Ok(None);
        };
        let (deadline, active): (Option<String>, Option<i64>) = conn.query_row(
            "SELECT deadline_at,active_secs FROM run_limits WHERE run_id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let now = Utc::now();
        let mut remaining = TimeDelta::MAX;
        if let Some(deadline) = deadline {
            remaining = remaining.min(deadline.parse::<DateTime<Utc>>()? - now);
        }
        if let Some(active) = active {
            remaining = remaining.min(
                TimeDelta::try_seconds(active).context("Invalid active budget")?
                    - active_time(&conn, id, now)?,
            );
        }
        ensure!(
            remaining > TimeDelta::zero(),
            "Worker budget exhausted before launch"
        );
        Ok(Some((
            Duration::from_secs(interval as u64),
            Duration::from_secs(cap as u64),
            remaining.to_std()?,
        )))
    }

    pub(crate) fn limit_reason(
        &self,
        id: &str,
        next: Option<(i64, &str)>,
    ) -> Result<Option<&'static str>> {
        stop(&self.connect()?, id, next)
    }

    pub fn limit_status(&self, id: &str) -> Result<Value> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        run(&tx, id)?;
        Ok(serde_json::to_value(snapshot(&tx, id, None, true)?)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "limited";

    fn create(store: &StateStore, repo: &Path, limits: RunLimits) -> Result<RunRecord> {
        let task = TaskSpec {
            task_id: 1,
            title: "Task".into(),
            spec: "Work".into(),
            allowed_paths: vec![],
            dod_commands: vec![],
            verification: None,
            depends_on: vec![],
        };
        store.create_limited_run(
            ID,
            repo,
            repo,
            "base",
            &[task],
            10,
            0.0,
            "mgr",
            None,
            limits,
        )
    }

    fn fixture(limits: RunLimits) -> Result<(tempfile::TempDir, StateStore)> {
        let tmp = tempfile::tempdir()?;
        let repo = tmp.path().join("repo");
        fs::create_dir(&repo)?;
        let store = StateStore::new(&tmp.path().join("state"), &[&repo])?;
        create(&store, &repo, limits)?;
        Ok((tmp, store))
    }

    #[test]
    fn legacy_reads_do_not_install_limits_or_receipts() -> Result<()> {
        let (_tmp, store) = fixture(RunLimits::default())?;
        let reopened = StateStore::open(&store.state_dir, &[], DEFAULT_DB_FILENAME, false)?;
        assert_eq!(reopened.limit_reason(ID, Some((1, "worker")))?, None);
        let status = reopened.limit_status(ID)?;
        assert!(status["deadline_at"].is_null());
        assert!(status["stop_reason"].is_null());
        let conn = reopened.connect()?;
        assert!(!has_table(&conn, "run_limits")?);
        assert!(!has_table(&conn, "turn_receipts")?);
        Ok(())
    }

    #[test]
    fn deadline_survives_restart_and_invalid_limits_roll_back_creation() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let repo = tmp.path().join("repo");
        fs::create_dir(&repo)?;
        let store = StateStore::new(&tmp.path().join("state"), &[&repo])?;
        for seconds in [-1, i64::MAX] {
            assert!(create(
                &store,
                &repo,
                RunLimits {
                    deadline_secs: Some(seconds),
                    ..Default::default()
                }
            )
            .is_err());
        }
        let run = create(
            &store,
            &repo,
            RunLimits {
                deadline_secs: Some(0),
                ..Default::default()
            },
        )?;
        let reopened = StateStore::open(&store.state_dir, &[], DEFAULT_DB_FILENAME, false)?;
        let status = reopened.limit_status(ID)?;
        assert_eq!(status["deadline_at"], run.created_at);
        assert_eq!(status["stop_reason"], "deadline_expired");
        assert_eq!(reopened.limit_reason(ID, None)?, Some("deadline_expired"));
        Ok(())
    }

    #[test]
    fn token_limit_uses_only_measured_receipts_and_saturates() -> Result<()> {
        let (_tmp, store) = fixture(RunLimits {
            tokens: Some(5),
            ..Default::default()
        })?;
        let action = store
            .schedule_action(ID, 1, 1, ActionKind::WorkerTurn, None, None)?
            .unwrap();
        store.dispatch_action(
            ID,
            1,
            action.action_id,
            "worker",
            "codex",
            "m",
            "high",
            None,
        )?;
        let conn = store.connect()?;
        conn.execute(
            r#"UPDATE outbox_actions SET payload_json='{"usage":{"input_tokens":999}}'"#,
            [],
        )?;
        assert_eq!(store.limit_reason(ID, None)?, None);
        store.settle(
            ID,
            1,
            action.action_id,
            Some(true),
            0.0,
            Some(&crate::adapters::TurnResult {
                input_tokens: Some(2),
                output_tokens: Some(3),
                ..Default::default()
            }),
        )?;
        assert_eq!(store.limit_status(ID)?["tokens_used"], 5);
        assert_eq!(
            store.limit_reason(ID, None)?,
            Some("token_budget_exhausted")
        );
        conn.execute(
            "UPDATE turn_receipts SET usage=?",
            [json!({"input_tokens":u64::MAX,"output_tokens":1}).to_string()],
        )?;
        assert_eq!(store.limit_status(ID)?["tokens_used"], u64::MAX);
        Ok(())
    }

    #[test]
    fn retry_cap_counts_fallback_but_not_first_attempts_or_existing_work() -> Result<()> {
        let (_tmp, store) = fixture(RunLimits {
            retries: Some(1),
            ..Default::default()
        })?;
        let conn = store.connect()?;
        let insert = "INSERT INTO attempts(run_id,attempt_id,task_id,action_id,role,harness,model,effort,status,started_at,ended_at)
            VALUES (?1,?2,1,?2,'worker',?3,'m','high','exited','2025-01-01T00:00:00Z','2025-01-01T00:00:01Z')";
        conn.execute(insert, (ID, 1, "codex"))?;
        assert_eq!(store.limit_reason(ID, Some((1, "worker")))?, None);
        conn.execute(insert, (ID, 2, "claude"))?;
        assert_eq!(
            store.limit_reason(ID, Some((1, "worker")))?,
            Some("retry_budget_exhausted")
        );
        assert_eq!(store.limit_reason(ID, Some((1, "reviewer")))?, None);
        assert_eq!(store.limit_reason(ID, Some((2, "worker")))?, None);
        assert_eq!(store.limit_reason(ID, None)?, None);
        assert_eq!(store.limit_status(ID)?["retries_used"], 1);
        Ok(())
    }

    #[test]
    fn worker_window_respects_spent_active_time_across_restarts() -> Result<()> {
        let (_tmp, store) = fixture(RunLimits {
            active_secs: Some(10),
            worker_timeout_secs: Some(3),
            worker_max_time_secs: Some(9),
            ..Default::default()
        })?;
        store.connect()?.execute("INSERT INTO attempts(run_id,attempt_id,task_id,action_id,role,harness,model,effort,status,started_at,ended_at)
            VALUES (?1,1,1,1,'worker','codex','m','high','exited','2025-01-01T00:00:00Z','2025-01-01T00:00:07.5Z')", [ID])?;
        let reopened = StateStore::open(&store.state_dir, &[], DEFAULT_DB_FILENAME, false)?;
        assert_eq!(
            reopened.worker_timing(ID)?,
            Some((
                Duration::from_secs(3),
                Duration::from_secs(9),
                Duration::from_millis(2500)
            ))
        );
        assert_eq!(reopened.limit_status(ID)?["worker_timeout_secs"], 3);
        Ok(())
    }

    #[test]
    fn active_cap_excludes_rests_and_counts_overlaps_once() -> Result<()> {
        let (_tmp, store) = fixture(RunLimits {
            active_secs: Some(2),
            ..Default::default()
        })?;
        let conn = store.connect()?;
        let insert = "INSERT INTO attempts(run_id,attempt_id,task_id,action_id,role,harness,model,effort,status,started_at,ended_at)
            VALUES (?1,?2,1,?2,'worker','codex','m','high','exited',?3,?4)";
        conn.execute(
            insert,
            (ID, 1, "2025-01-01T00:00:00Z", "2025-01-01T00:00:01Z"),
        )?;
        conn.execute(
            insert,
            (ID, 2, "2025-01-01T00:00:00.5Z", "2025-01-01T00:00:01.5Z"),
        )?;
        assert_eq!(store.limit_reason(ID, None)?, None);
        conn.execute(
            insert,
            (ID, 3, "2025-01-02T00:00:00Z", "2025-01-02T00:00:00.5Z"),
        )?;
        assert_eq!(store.limit_status(ID)?["active_secs_used"], 2);
        assert_eq!(
            store.limit_reason(ID, None)?,
            Some("active_budget_exhausted")
        );
        Ok(())
    }
}
