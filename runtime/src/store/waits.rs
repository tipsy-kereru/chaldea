//! Waits fence admission; releasing one never changes a task, decision or outbox action.
use super::*;
use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};

fn install(conn: &Connection) -> Result<()> {
    // Keep delivered event IDs for the lifetime of the run. Timers instead refresh in place.
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS task_waits(
            run_id TEXT NOT NULL, task_id INTEGER NOT NULL, kind TEXT NOT NULL,
            event_id TEXT, received_at TEXT, wake_at TEXT, delay_secs INTEGER,
            CHECK ((event_id IS NULL) != (wake_at IS NULL)), UNIQUE(run_id,event_id),
            FOREIGN KEY(run_id,task_id) REFERENCES tasks(run_id,task_id) ON DELETE CASCADE);
         CREATE UNIQUE INDEX IF NOT EXISTS task_wait_timers ON task_waits(run_id,task_id,kind)
            WHERE event_id IS NULL;
         CREATE INDEX IF NOT EXISTS task_wait_pending ON task_waits(run_id,task_id)
            WHERE received_at IS NULL;",
    )?;
    Ok(())
}

pub(super) fn deadline(conn: &Connection, id: &str) -> Result<Option<DateTime<Utc>>> {
    if !has_table(conn, "run_limits")? {
        return Ok(None);
    }
    let at = conn
        .query_row(
            "SELECT deadline_at FROM run_limits WHERE run_id=? AND deadline_at IS NOT NULL",
            [id],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    Ok(at.map(|s| s.parse()).transpose()?)
}

fn validate_key(key: &str) -> Result<()> {
    ensure!(
        (1..=128).contains(&key.len())
            && key.as_bytes()[0].is_ascii_alphanumeric()
            && key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b)),
        "Invalid event ID"
    );
    Ok(())
}

fn fresh(conn: &Connection, run: &RunRecord, tid: i64) -> Result<bool> {
    let id = run.run_id.as_str();
    Ok(run.status == RunStatus::Active
        && deadline(conn, id)?.is_some_and(|at| at > Utc::now())
        && conn
            .prepare(
                "SELECT 1 FROM tasks WHERE run_id=?1 AND task_id=?2 AND status='ready'
                 AND pre_block_status IS NULL AND consecutive_failures=0 AND review_round=0
                 AND NOT EXISTS(SELECT 1 FROM outbox_actions WHERE run_id=?1 AND task_id=?2)
                 AND NOT EXISTS(SELECT 1 FROM attempts WHERE run_id=?1 AND task_id=?2)
                 AND NOT EXISTS(SELECT 1 FROM decisions WHERE run_id=?1 AND task_id=?2 AND status='open')",
            )?
            .exists((id, tid))?)
}

// Fixed-width UTC keeps SQLite comparisons exact even for subsecond provider resets.
fn timestamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Nanos, true)
}

pub(super) fn waiting(conn: &Connection, id: &str, tid: i64) -> Result<bool> {
    Ok(has_table(conn, "task_waits")?
        && conn
            .prepare(
                "SELECT 1 FROM task_waits WHERE run_id=? AND task_id=? AND received_at IS NULL
                 AND (wake_at IS NULL OR wake_at>?)",
            )?
            .exists((id, tid, timestamp(Utc::now())))?)
}

fn set_timer(
    conn: &Connection,
    id: &str,
    tid: i64,
    kind: &str,
    at: DateTime<Utc>,
    delay: Option<i64>,
) -> Result<()> {
    conn.execute(
        "INSERT INTO task_waits(run_id,task_id,kind,wake_at,delay_secs) VALUES (?,?,?,?,?)
         ON CONFLICT(run_id,task_id,kind) WHERE event_id IS NULL DO UPDATE SET
         wake_at=MAX(wake_at,excluded.wake_at), delay_secs=excluded.delay_secs",
        (id, tid, kind, timestamp(at), delay),
    )?;
    Ok(())
}

pub(super) fn timer(
    conn: &Connection,
    id: &str,
    tid: i64,
    kind: &str,
    wake_at: &str,
) -> Result<()> {
    let at = DateTime::parse_from_rfc3339(wake_at)?.with_timezone(&Utc);
    install(conn)?;
    set_timer(conn, id, tid, kind, at, None)
}

impl StateStore {
    /// The trusted CLI holds the manager lock throughout registration.
    pub fn await_event(&self, id: &str, tid: i64, kind: &str, key: &str) -> Result<bool> {
        ensure!(
            matches!(kind, "build" | "test" | "ci"),
            "Invalid event kind"
        );
        validate_key(key)?;
        self.mutate(id, None, |conn, run| {
            ensure!(
                fresh(conn, &run, tid)?,
                "Event registration requires a fresh ready task in an active run with a future deadline"
            );
            if let Some(reason) =
                worktree_conflict(&self.state_dir, conn, &run, ActionKind::WorkerTurn, tid)?
            {
                return Err(InvariantViolationError(reason).into());
            }
            install(conn)?;
            let inserted = conn.execute(
                "INSERT INTO task_waits(run_id,task_id,kind,event_id) VALUES (?,?,?,?)
                 ON CONFLICT(run_id,event_id) DO NOTHING",
                (id, tid, kind, key),
            )?;
            if inserted == 0 {
                ensure!(
                    conn.prepare("SELECT 1 FROM task_waits WHERE run_id=? AND task_id=? AND kind=? AND event_id=?")?
                        .exists((id, tid, kind, key))?,
                    "Event ID already bound to another wait"
                );
            }
            Ok(inserted == 1)
        })
    }

    pub fn signal_event(&self, id: &str, tid: i64, key: &str) -> Result<bool> {
        validate_key(key)?;
        self.mutate(id, None, |conn, run| {
            if !has_table(conn, "task_waits")? || !fresh(conn, &run, tid)? {
                return Ok(false);
            }
            Ok(conn.execute(
                "UPDATE task_waits SET received_at=? WHERE run_id=? AND task_id=?
                 AND event_id=? AND received_at IS NULL",
                (utc_now(), id, tid, key),
            )? == 1)
        })
    }

    pub(crate) fn waits(&self, id: &str) -> Result<Vec<Value>> {
        let conn = self.connect()?;
        if !has_table(&conn, "task_waits")? {
            return Ok(Vec::new());
        }
        let mut stmt = conn.prepare(
            "SELECT task_id,kind,wake_at,event_id FROM task_waits
             WHERE run_id=? AND received_at IS NULL AND (wake_at IS NULL OR wake_at>?)
             ORDER BY task_id,kind,event_id",
        )?;
        let rows = stmt.query_map((id, timestamp(Utc::now())), |r| {
            Ok(json!({
                "task_id": r.get::<_, i64>(0)?, "kind": r.get_ref(1)?.as_str()?,
                "wake_at": r.get_ref(2)?.as_str_or_null()?, "event_id": r.get_ref(3)?.as_str_or_null()?
            }))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn defer_resource(&self, id: &str, epoch: i64, tid: i64) -> Result<()> {
        self.mutate(id, Some(epoch), |conn, run| {
            let deadline = deadline(conn, id)?.context("Resource wait requires a deadline")?;
            let now = Utc::now();
            if !launch_allowed(&run) || now >= deadline {
                return Ok(());
            }
            install(conn)?;
            let delay = conn
                .query_row(
                    "SELECT MIN(delay_secs*2,30) FROM task_waits WHERE run_id=? AND task_id=?
                     AND kind='resource' AND event_id IS NULL",
                    (id, tid),
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or(1);
            let wake = (now + TimeDelta::seconds(delay)).min(deadline);
            set_timer(conn, id, tid, "resource", wake, Some(delay))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "wait";

    fn fixture(seconds: Option<i64>) -> Result<(tempfile::TempDir, StateStore)> {
        let tmp = tempfile::tempdir()?;
        let repo = tmp.path().join("repo");
        fs::create_dir(&repo)?;
        let store = StateStore::new(&tmp.path().join("state"), &[&repo])?;
        let tasks = [1, 2].map(|task_id| TaskSpec {
            task_id,
            title: "Task".into(),
            spec: "Work".into(),
            allowed_paths: vec![],
            dod_commands: vec![],
            verification: None,
            depends_on: vec![],
        });
        let limits = RunLimits {
            deadline_secs: seconds,
            ..Default::default()
        };
        store.create_limited_run(
            ID, &repo, &repo, "base", &tasks, 10, 0.0, "mgr", None, limits,
        )?;
        Ok((tmp, store))
    }

    #[test]
    fn registration_requires_fresh_work_and_never_installs_on_read() -> Result<()> {
        let (_tmp, store) = fixture(None)?;
        assert!(store.waits(ID)?.is_empty());
        assert!(!waiting(&store.connect()?, ID, 1)?);
        assert!(!store.signal_event(ID, 1, "build-1")?);
        assert!(store.await_event(ID, 1, "build", "build-1").is_err());
        assert!(!has_table(&store.connect()?, "task_waits")?);

        let (_tmp, store) = fixture(Some(3600))?;
        for bad in ["", "-flag", "a\nb", "../path", &"a".repeat(129)] {
            assert!(store.await_event(ID, 1, "ci", bad).is_err());
        }
        assert!(store.await_event(ID, 1, "decision", "key").is_err());
        let action = store
            .schedule_action(ID, 1, 1, ActionKind::WorkerTurn, None, None)?
            .unwrap();
        assert!(store.await_event(ID, 1, "ci", "key").is_err());
        store.dispatch_action(ID, 1, action.action_id, "worker", "codex", "m", "h", None)?;
        assert!(store.await_event(ID, 2, "ci", "key").is_err());
        Ok(())
    }

    #[test]
    fn only_the_registered_delivery_releases_its_gate_across_restart() -> Result<()> {
        let (_tmp, store) = fixture(Some(3600))?;
        assert!(store.await_event(ID, 1, "build", "b1")?);
        assert!(!store.await_event(ID, 1, "build", "b1")?);
        assert!(store.await_event(ID, 1, "ci", "c1")?);
        let store = StateStore::open(&store.state_dir, &[], DEFAULT_DB_FILENAME, false)?;
        store.restart_manager(ID, "next")?;
        assert!(!store.signal_event(ID, 2, "b1")?);
        assert!(!store.signal_event(ID, 1, "b2")?);
        assert!(store.signal_event(ID, 1, "b1")?);
        assert!(!store.signal_event(ID, 1, "b1")?);
        assert!(!store.await_event(ID, 1, "build", "b1")?);
        assert!(store.await_event(ID, 2, "test", "b1").is_err());
        assert_eq!(
            store.waits(ID)?,
            [json!({"task_id":1,"kind":"ci","wake_at":null,"event_id":"c1"})]
        );
        assert!(waiting(&store.connect()?, ID, 1)?);
        assert!(!waiting(&store.connect()?, ID, 2)?);
        assert!(store.signal_event(ID, 1, "c1")?);
        assert!(!waiting(&store.connect()?, ID, 1)?);
        assert_eq!(store.get_run(ID)?.turns_used, 0);
        Ok(())
    }

    #[test]
    fn held_expired_and_cancelled_deliveries_are_inert() -> Result<()> {
        let (_tmp, store) = fixture(Some(3600))?;
        assert!(store.await_event(ID, 1, "test", "test1")?);
        store.receive_delivery_and_schedule(
            ID,
            1,
            1,
            1,
            DeliveryOutcome::PermissionDenied,
            DeliveryOptions {
                attempt_id: Some(0),
                ..Default::default()
            },
        )?;
        assert!(!store.signal_event(ID, 1, "test1")?);
        let open = store.list_decisions(ID, true)?;
        assert_eq!(open.len(), 1);
        store.resolve_decision(ID, 1, open[0].decision_id, true, "approved")?;
        let conn = store.connect()?;
        assert!(waiting(&conn, ID, 1)?);
        conn.execute(
            "UPDATE run_limits SET deadline_at='2000-01-01T00:00:00Z'",
            [],
        )?;
        assert!(!store.signal_event(ID, 1, "test1")?);
        assert!(waiting(&conn, ID, 1)?);
        conn.execute(
            "UPDATE run_limits SET deadline_at='2099-01-01T00:00:00Z'",
            [],
        )?;
        store.cancel_run(ID)?;
        assert!(!store.signal_event(ID, 1, "test1")?);
        assert!(waiting(&conn, ID, 1)?);
        Ok(())
    }

    #[test]
    fn independent_timers_survive_restart_and_cannot_be_signalled() -> Result<()> {
        let (_tmp, store) = fixture(Some(3600))?;
        assert!(store.await_event(ID, 1, "ci", "job")?);
        store.transaction(|conn| {
            timer(conn, ID, 1, "rate_limit", "2099-01-01T02:00:00+02:00")?;
            timer(conn, ID, 1, "rate_limit", "2000-01-01T00:00:00Z")?;
            timer(conn, ID, 2, "rate_limit", "2000-01-01T00:00:00Z")
        })?;
        assert!(store.signal_event(ID, 1, "job")?);
        assert!(!store.signal_event(ID, 1, "rate_limit")?);
        let store = StateStore::open(&store.state_dir, &[], DEFAULT_DB_FILENAME, false)?;
        let conn = store.connect()?;
        assert!(waiting(&conn, ID, 1)?);
        assert!(!waiting(&conn, ID, 2)?);
        assert_eq!(
            store.waits(ID)?[0]["wake_at"],
            "2099-01-01T00:00:00.000000000Z"
        );
        store.restart_manager(ID, "next")?;
        assert!(store.defer_resource(ID, 1, 1).is_err());
        let cap = timestamp(Utc::now() + TimeDelta::seconds(20));
        conn.execute("UPDATE run_limits SET deadline_at=?", [&cap])?;
        for seconds in [1, 2, 4, 8, 16, 30, 30] {
            store.defer_resource(ID, 2, 1)?;
            let delay: i64 = conn.query_row(
                "SELECT delay_secs FROM task_waits WHERE kind='resource'",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(delay, seconds);
        }
        let waits = store.waits(ID)?;
        assert_eq!(waits.len(), 2);
        assert_eq!(waits[1]["wake_at"], cap);
        assert_eq!(store.get_run(ID)?.turns_used, 0);
        Ok(())
    }
}
