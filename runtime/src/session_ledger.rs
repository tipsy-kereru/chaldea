//! Run-owned session ledger, single-target sweep, and completion gate (D042).
//!
//! Enforces Close-on-Reconcile mechanically: only sessions explicitly registered
//! to a given `run_id` are ever swept, never bulk `--all`, blanket kills, prior
//! runs' sessions, or user interactive shells.

use crate::adapters::{resolve_binary, run_capture, Captured};
use crate::orca_bridge::resolve_orca_binary;
use crate::process_fence::{get_process_start_marker, terminate_single_pid, verify_process_exited};
use crate::store::{has_table, utc_now, StateStore};
use crate::supervisor::validate_run_id;
use anyhow::{bail, ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

pub(crate) fn sessions_block(conn: &Connection, run_id: &str, final_gate: bool) -> Result<bool> {
    Ok(has_table(conn, "owned_sessions")?
        && conn
            .prepare(
                "SELECT 1 FROM owned_sessions WHERE run_id=?1 AND state != 'closed'
             AND (?2 OR state != 'open')",
            )?
            .exists((run_id, final_gate))?)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SessionRole {
    Worker,
    Reviewer,
    Research,
    Verify,
    Helper,
}

impl SessionRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Worker => "worker",
            Self::Reviewer => "reviewer",
            Self::Research => "research",
            Self::Verify => "verify",
            Self::Helper => "helper",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "worker" => Ok(Self::Worker),
            "reviewer" => Ok(Self::Reviewer),
            "research" => Ok(Self::Research),
            "verify" => Ok(Self::Verify),
            "helper" => Ok(Self::Helper),
            _ => bail!("Invalid session role: {value}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SessionSurface {
    OrcaWorker,
    OrcaTerminal,
    Claude,
    Omp,
    Pid,
}

impl SessionSurface {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OrcaWorker => "orca-worker",
            Self::OrcaTerminal => "orca-terminal",
            Self::Claude => "claude",
            Self::Omp => "omp",
            Self::Pid => "pid",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "orca-worker" => Ok(Self::OrcaWorker),
            "orca-terminal" => Ok(Self::OrcaTerminal),
            "claude" => Ok(Self::Claude),
            "omp" => Ok(Self::Omp),
            "pid" => Ok(Self::Pid),
            _ => bail!("Invalid session surface: {value}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SessionState {
    Open,
    Reconciled,
    Closing,
    Closed,
    Unconfirmed,
}

impl SessionState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Reconciled => "reconciled",
            Self::Closing => "closing",
            Self::Closed => "closed",
            Self::Unconfirmed => "unconfirmed",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "open" => Ok(Self::Open),
            "reconciled" => Ok(Self::Reconciled),
            "closing" => Ok(Self::Closing),
            "closed" => Ok(Self::Closed),
            "unconfirmed" => Ok(Self::Unconfirmed),
            _ => bail!("Invalid session state: {value}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnedSession {
    pub session_key: String,
    pub run_id: String,
    pub task_id: i64,
    pub role: SessionRole,
    pub surface: SessionSurface,
    pub handle: String,
    pub pid: Option<u32>,
    pub pid_start_marker: Option<String>,
    pub keep_reason: Option<String>,
    pub state: SessionState,
    pub registered_at: String,
    pub closed_at: Option<String>,
    pub close_evidence: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RegisterSession {
    pub run_id: String,
    pub task_id: i64,
    pub role: SessionRole,
    pub surface: SessionSurface,
    pub handle: String,
    pub pid: Option<u32>,
    pub pid_start_marker: Option<String>,
    pub keep_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloseOutcome {
    pub confirmed_closed: bool,
    pub evidence: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SweepEntry {
    pub session_key: String,
    pub surface: SessionSurface,
    pub handle: String,
    pub state: SessionState,
    pub evidence: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SweepReport {
    pub run_id: String,
    pub attempted: usize,
    pub closed: usize,
    pub unconfirmed: usize,
    pub skipped_kept: usize,
    pub entries: Vec<SweepEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionCheckReport {
    pub run_id: String,
    pub final_gate: bool,
    pub passed: bool,
    pub open_completed_sessions: usize,
    pub open_active_sessions: usize,
    pub unconfirmed_exits: usize,
    pub closed_sessions: usize,
    pub blocking: Vec<OwnedSession>,
}

pub trait SessionCloser {
    fn close_session(&self, session: &OwnedSession) -> CloseOutcome;
    fn observe_exit(&self, session: &OwnedSession) -> CloseOutcome;
}

pub struct DefaultSessionCloser;

fn clean_label(value: &str, field: &str) -> Result<String> {
    let trimmed = value.trim();
    ensure!(
        !trimmed.is_empty() && !trimmed.chars().any(char::is_control),
        "Invalid {field}"
    );
    Ok(trimmed.to_owned())
}

fn valid_handle(handle: &str) -> bool {
    !handle.is_empty()
        && !handle.starts_with('-')
        && handle
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
}

fn row_to_session(row: &Row<'_>) -> rusqlite::Result<OwnedSession> {
    let role_s: String = row.get("role")?;
    let surface_s: String = row.get("surface")?;
    let state_s: String = row.get("state")?;
    let pid: Option<i64> = row.get("pid")?;
    let role = SessionRole::parse(&role_s).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, e.into())
    })?;
    let surface = SessionSurface::parse(&surface_s).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, e.into())
    })?;
    let state = SessionState::parse(&state_s).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(9, rusqlite::types::Type::Text, e.into())
    })?;
    Ok(OwnedSession {
        session_key: row.get("session_key")?,
        run_id: row.get("run_id")?,
        task_id: row.get("task_id")?,
        role,
        surface,
        handle: row.get("handle")?,
        pid: pid.and_then(|v| u32::try_from(v).ok()),
        pid_start_marker: row.get("pid_start_marker")?,
        keep_reason: row.get("keep_reason")?,
        state,
        registered_at: row.get("registered_at")?,
        closed_at: row.get("closed_at")?,
        close_evidence: row.get("close_evidence")?,
    })
}

pub fn register_session(store: &StateStore, req: RegisterSession) -> Result<OwnedSession> {
    validate_run_id(&req.run_id)?;
    ensure!(req.task_id >= 0, "task_id must be non-negative");
    let handle = clean_label(&req.handle, "session handle")?;
    ensure!(
        valid_handle(&handle),
        "Expected a single session identifier, not an option"
    );
    let keep_reason = match req.keep_reason {
        Some(r) if !r.trim().is_empty() => Some(clean_label(&r, "keep_reason")?),
        _ => None,
    };
    let pid = if req.surface == SessionSurface::Pid {
        let parsed = handle
            .parse::<u32>()
            .context("Expected a numeric PID handle")?;
        ensure!(
            parsed.to_string() == handle && req.pid.is_none_or(|p| p == parsed),
            "PID must match the canonical handle"
        );
        Some(parsed)
    } else {
        req.pid
    };
    let marker = if let Some(pid) = pid {
        ensure!(pid > 0 && pid != std::process::id(), "Invalid session PID");
        let actual = get_process_start_marker(pid).context("Cannot establish PID generation")?;
        ensure!(
            req.pid_start_marker.as_ref().is_none_or(|m| m == &actual),
            "PID changed"
        );
        Some(actual)
    } else {
        ensure!(req.pid_start_marker.is_none(), "Start marker without PID");
        None
    };
    let mut key = format!("{}:{handle}", req.surface.as_str());
    if req.surface == SessionSurface::Omp {
        let (_, generation) = omp_unit(&handle)?;
        key.push(':');
        key.push_str(&generation);
    }
    let now = utc_now();

    store.transaction(|conn| {
        if let Some(pid) = pid {
            ensure!(
                !conn
                    .prepare(
                        "SELECT 1 FROM owned_sessions WHERE pid=?1 AND pid_start_marker=?2
                     AND run_id!=?3 AND state!='closed'",
                    )?
                    .exists(params![pid, marker, req.run_id])?,
                "PID generation already owned by another run"
            );
        }
        if let Some(existing) = conn
            .query_row(
                "SELECT * FROM owned_sessions WHERE handle=?1 AND state!='closed'
                 AND (surface=?2 OR (run_id=?3 AND task_id=?4))",
                params![handle, req.surface.as_str(), req.run_id, req.task_id],
                row_to_session,
            )
            .optional()?
        {
            ensure!(
                existing.run_id == req.run_id
                    && existing.task_id == req.task_id
                    && existing.role == req.role
                    && existing.pid == pid
                    && existing.pid_start_marker == marker
                    && existing.keep_reason == keep_reason
                    && existing.session_key == key,
                "Conflicting ownership or generation for {key}"
            );
            return Ok(existing);
        }
        // Keep closed receipts, but never return one for a fresh launch with a reused handle.
        conn.execute(
            "UPDATE owned_sessions SET session_key=?1 WHERE session_key=?2 AND state='closed'",
            params![format!("history:{}", uuid::Uuid::new_v4()), key],
        )?;
        conn.execute(
            "INSERT INTO owned_sessions (
                session_key, run_id, task_id, role, surface, handle, pid,
                pid_start_marker, keep_reason, state, registered_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'open', ?10)",
            params![
                key,
                req.run_id,
                req.task_id,
                req.role.as_str(),
                req.surface.as_str(),
                handle,
                pid.map(i64::from),
                marker,
                keep_reason,
                now,
            ],
        )?;
        conn.query_row(
            "SELECT * FROM owned_sessions WHERE session_key = ?",
            [&key],
            row_to_session,
        )
        .map_err(Into::into)
    })
}

/// Mark exactly one verified launch as eligible for immediate sweep.
pub fn mark_reconciled(
    store: &StateStore,
    run_id: &str,
    task_id: i64,
    handle: &str,
) -> Result<usize> {
    validate_run_id(run_id)?;
    store.transaction(|conn| {
        let updated = conn.execute(
            "UPDATE owned_sessions SET state='reconciled'
             WHERE run_id=?1 AND task_id=?2 AND handle=?3 AND state='open'",
            params![run_id, task_id, handle],
        )?;
        ensure!(
            updated == 1,
            "Expected one open session with this exact handle"
        );
        Ok(updated)
    })
}

pub fn list_sessions(store: &StateStore, run_id: Option<&str>) -> Result<Vec<OwnedSession>> {
    if let Some(id) = run_id {
        validate_run_id(id)?;
    }
    store.inspect(|conn| {
        let mut stmt = conn.prepare(
            "SELECT * FROM owned_sessions WHERE ?1 IS NULL OR run_id=?1
             ORDER BY run_id, task_id, registered_at",
        )?;
        let sessions = stmt
            .query_map([run_id], row_to_session)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if let Some(id) = run_id {
            ensure!(
                !sessions.is_empty()
                    || conn
                        .prepare("SELECT 1 FROM runs WHERE run_id=?")?
                        .exists([id])?,
                "Unknown session run: {id}"
            );
        }
        Ok(sessions)
    })
}

/// Only a fresh claim can signal; an interrupted close is reconciled by observation.
pub fn sweep_sessions(
    store: &StateStore,
    run_id: &str,
    task_id: Option<i64>,
    include_kept: bool,
    closer: &dyn SessionCloser,
) -> Result<SweepReport> {
    validate_run_id(run_id)?;
    // A second sweeper may observe a crash, never race an in-flight close call.
    let _lease = store.manager_lock(&format!("session-sweep:{run_id}"))?;
    let all = list_sessions(store, Some(run_id))?;
    let mut skipped_kept = 0usize;
    let mut candidates = Vec::new();
    for session in all {
        if task_id.is_some_and(|tid| session.task_id != tid) {
            continue;
        }
        if matches!(session.state, SessionState::Closed | SessionState::Open) {
            continue;
        }
        if !include_kept && session.keep_reason.is_some() {
            skipped_kept += 1;
            continue;
        }
        candidates.push(session);
    }

    let mut closed = 0usize;
    let mut unconfirmed = 0usize;
    let mut entries = Vec::with_capacity(candidates.len());

    for session in candidates {
        let mut outcome = if session.state == SessionState::Reconciled {
            let claimed = store.transaction(|conn| {
                Ok(conn.execute(
                    "UPDATE owned_sessions SET state='closing'
                     WHERE session_key=?1 AND run_id=?2 AND registered_at=?3 AND state='reconciled'",
                    params![session.session_key, run_id, session.registered_at],
                )? == 1)
            })?;
            if !claimed {
                continue;
            }
            closer.close_session(&session)
        } else {
            closer.observe_exit(&session)
        };
        if outcome.confirmed_closed && session.pid.is_some() {
            outcome = confirm_pid(&session);
        }
        let next_state = if outcome.confirmed_closed {
            closed += 1;
            SessionState::Closed
        } else {
            unconfirmed += 1;
            SessionState::Unconfirmed
        };
        let closed_at = outcome.confirmed_closed.then(utc_now);
        store.transaction(|conn| {
            conn.execute(
                "UPDATE owned_sessions
                 SET state = ?1, closed_at = COALESCE(?2, closed_at), close_evidence = ?3
                 WHERE session_key = ?4 AND run_id = ?5 AND registered_at = ?6
                 AND state IN ('closing','unconfirmed')",
                params![
                    next_state.as_str(),
                    closed_at,
                    outcome.evidence,
                    session.session_key,
                    run_id,
                    session.registered_at
                ],
            )?;
            Ok(())
        })?;
        entries.push(SweepEntry {
            session_key: session.session_key,
            surface: session.surface,
            handle: session.handle,
            state: next_state,
            evidence: outcome.evidence,
        });
    }

    Ok(SweepReport {
        run_id: run_id.to_owned(),
        attempted: entries.len(),
        closed,
        unconfirmed,
        skipped_kept,
        entries,
    })
}

/// Mechanical completion gate: fails if any reconciled/unconfirmed session (or,
/// with `final_gate`, any session owned by `run_id`) has not been confirmed closed.
pub fn check_sessions(
    store: &StateStore,
    run_id: &str,
    final_gate: bool,
) -> Result<SessionCheckReport> {
    validate_run_id(run_id)?;
    let sessions = list_sessions(store, Some(run_id))?;
    let mut open_completed = 0usize;
    let mut open_active = 0usize;
    let mut unconfirmed = 0usize;
    let mut closed = 0usize;
    let mut blocking = Vec::new();

    for session in sessions {
        match session.state {
            SessionState::Closed => closed += 1,
            SessionState::Open => {
                open_active += 1;
                if final_gate {
                    blocking.push(session);
                }
            }
            SessionState::Reconciled | SessionState::Closing => {
                open_completed += 1;
                blocking.push(session);
            }
            SessionState::Unconfirmed => {
                unconfirmed += 1;
                blocking.push(session);
            }
        }
    }

    Ok(SessionCheckReport {
        run_id: run_id.to_owned(),
        final_gate,
        passed: blocking.is_empty(),
        open_completed_sessions: open_completed,
        open_active_sessions: open_active,
        unconfirmed_exits: unconfirmed,
        closed_sessions: closed,
        blocking,
    })
}

fn outcome(confirmed_closed: bool, evidence: impl Into<String>) -> CloseOutcome {
    CloseOutcome {
        confirmed_closed,
        evidence: evidence.into(),
    }
}

fn command(bin: &str, args: &[&str]) -> Result<Captured> {
    let cap = run_capture(bin, args, Path::new("."), Duration::from_secs(15))?;
    ensure!(cap.code == 0, "Control command exited {}", cap.code);
    Ok(cap)
}

fn orca_json(orca: &str, args: &[&str]) -> Result<Value> {
    let mut response: Value = serde_json::from_str(&command(orca, args)?.stdout)?;
    ensure!(
        response["ok"] == true && response["result"].is_object(),
        "Invalid Orca response"
    );
    Ok(response["result"].take())
}

fn worker_action(row: &Value, handle: &str) -> Result<&'static str> {
    ensure!(row["dispatchId"] == handle, "Wrong dispatch");
    match (row["terminalState"].as_str(), row["liveness"].as_str()) {
        (Some("released"), Some("exited")) => Ok("closed"),
        (Some("reclaimable"), Some("live" | "exited")) => Ok("worker-release"),
        (Some("active"), Some("live"))
            if matches!(row["state"].as_str(), Some("cancelled" | "superseded")) =>
        {
            Ok("worker-stop")
        }
        _ => bail!("Unconfirmed Orca resource state"),
    }
}

fn orca_worker(orca: &str, handle: &str, close: bool) -> Result<bool> {
    let inspect = || {
        let row = orca_json(
            orca,
            &[
                "orchestration",
                "worker-show",
                "--dispatch",
                handle,
                "--json",
            ],
        )?;
        worker_action(&row, handle)
    };
    let action = inspect()?;
    if action == "closed" || !close {
        return Ok(action == "closed");
    }
    // A failed release is never permission to escalate to worker-stop.
    let receipt = orca_json(
        orca,
        &["orchestration", action, "--dispatch", handle, "--json"],
    )?;
    ensure!(
        receipt.get("dispatchId").is_none_or(|id| id == handle)
            && ![
                "state",
                "status",
                "terminalState",
                "liveness",
                "processAction"
            ]
            .iter()
            .any(|&key| {
                matches!(
                    receipt[key].as_str(),
                    Some(
                        "release_unknown"
                            | "stop_unknown"
                            | "release_pending"
                            | "retained"
                            | "unverifiable"
                    )
                )
            }),
        "Orca release uncertain"
    );
    Ok(inspect()? == "closed")
}

fn terminal_absent(list: &Value, handle: &str) -> Result<bool> {
    let rows = list["terminals"]
        .as_array()
        .context("Missing terminal list")?;
    ensure!(
        list["truncated"] == false
            && list["totalCount"] == rows.len()
            && rows
                .iter()
                .all(|t| t["handle"].as_str().is_some_and(valid_handle)),
        "Incomplete terminal list"
    );
    Ok(!rows.iter().any(|t| t["handle"] == handle))
}

fn claude_absent(list: &Value, handle: &str) -> Result<bool> {
    for row in list.as_array().context("Invalid Claude agents list")? {
        let mut identified = false;
        for field in ["id", "sessionId", "session_id"] {
            if let Some(id) = row.get(field) {
                ensure!(
                    id.as_str().is_some_and(valid_handle),
                    "Invalid Claude session identifier"
                );
                if id == handle {
                    return Ok(false);
                }
                identified = true;
            }
        }
        ensure!(identified, "Unknown Claude agent schema");
    }
    Ok(true)
}

fn omp_target<'a>(list: &'a Value, handle: &str) -> Result<(&'a str, &'a str)> {
    let mut found = None;
    for report in list["reports"].as_array().context("Missing OMP reports")? {
        for unit in report["units"].as_array().context("Missing OMP units")? {
            if unit["id"] == handle {
                ensure!(found.is_none(), "Ambiguous OMP unit");
                found = Some((
                    unit["state"].as_str().context("Missing OMP state")?,
                    unit["generation"]
                        .as_str()
                        .filter(|s| valid_handle(s))
                        .context("Missing OMP generation")?,
                ));
            }
        }
    }
    found.context("OMP unit not found in this scope; use the exact launch ID")
}

fn omp_unit(handle: &str) -> Result<(String, String)> {
    let bin = resolve_binary("omp", None).context("OMP unavailable")?;
    let cap = command(&bin, &["ps", "list", "--plain", "--json"])?;
    let list = serde_json::from_str(&cap.stdout)?;
    let (state, generation) = omp_target(&list, handle)?;
    Ok((state.to_owned(), generation.to_owned()))
}

fn omp_exited(session: &OwnedSession, close: bool) -> Result<bool> {
    let inspect = || {
        let (state, generation) = omp_unit(&session.handle)?;
        ensure!(
            session.session_key == format!("omp:{}:{generation}", session.handle),
            "OMP generation changed"
        );
        Ok::<_, anyhow::Error>(matches!(state.as_str(), "exited" | "stopped"))
    };
    let exited = inspect()?;
    if close && !exited {
        let bin = resolve_binary("omp", None).context("OMP unavailable")?;
        command(&bin, &["ps", "stop", &session.handle])?;
        return inspect();
    }
    Ok(exited)
}

fn confirm_pid(session: &OwnedSession) -> CloseOutcome {
    let Some(marker) = session
        .pid_start_marker
        .as_deref()
        .filter(|s| !s.is_empty())
    else {
        return outcome(false, "missing_pid_generation");
    };
    let check = verify_process_exited(session.pid, Some(marker));
    outcome(check.confirmed_exited, check.reason)
}

fn process_session(session: &OwnedSession, close: bool) -> Result<bool> {
    let handle = &session.handle;
    ensure!(valid_handle(handle), "Invalid session identifier");
    if let Some(pid) = session.pid {
        ensure!(
            pid > 0
                && session
                    .pid_start_marker
                    .as_ref()
                    .is_some_and(|s| !s.is_empty()),
            "Missing PID identity"
        );
    }
    match session.surface {
        SessionSurface::OrcaWorker => {
            let orca = resolve_orca_binary().context("Orca unavailable")?;
            orca_worker(&orca, handle, close)
        }
        SessionSurface::OrcaTerminal => {
            let orca = resolve_orca_binary().context("Orca unavailable")?;
            if close {
                orca_json(
                    &orca,
                    &["terminal", "close", "--terminal", handle, "--json"],
                )?;
            }
            let list = orca_json(&orca, &["terminal", "list", "--limit", "10000", "--json"])?;
            terminal_absent(&list, handle)
        }
        SessionSurface::Claude => {
            let bin = resolve_binary("claude", None).context("Claude unavailable")?;
            if close {
                command(&bin, &["stop", handle])?;
            }
            let cap = command(&bin, &["agents", "--json"])?;
            claude_absent(&serde_json::from_str(&cap.stdout)?, handle)
        }
        SessionSurface::Omp => omp_exited(session, close),
        SessionSurface::Pid => {
            let pid = session.pid.context("Missing PID")?;
            ensure!(
                pid.to_string() == *handle && pid != std::process::id(),
                "PID identity mismatch"
            );
            if close {
                let term = terminate_single_pid(pid, session.pid_start_marker.as_deref(), 2.0);
                ensure!(term.confirmed_exited, "PID termination: {}", term.reason);
            }
            Ok(confirm_pid(session).confirmed_closed)
        }
    }
}

fn observe_or_close(session: &OwnedSession, close: bool) -> CloseOutcome {
    match process_session(session, close) {
        Ok(true) => outcome(true, "target_exit_confirmed"),
        Ok(false) => outcome(false, "target_exit_unconfirmed"),
        Err(e) => outcome(false, e.to_string()),
    }
}

impl SessionCloser for DefaultSessionCloser {
    fn close_session(&self, session: &OwnedSession) -> CloseOutcome {
        observe_or_close(session, true)
    }

    fn observe_exit(&self, session: &OwnedSession) -> CloseOutcome {
        observe_or_close(session, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::process::{Command, Stdio};
    use tempfile::tempdir;
    use wait_timeout::ChildExt;

    struct MockCloser {
        seen: RefCell<Vec<String>>,
        confirm: bool,
        evidence: &'static str,
    }

    impl SessionCloser for MockCloser {
        fn close_session(&self, session: &OwnedSession) -> CloseOutcome {
            self.seen.borrow_mut().push(session.session_key.clone());
            outcome(self.confirm, self.evidence)
        }

        fn observe_exit(&self, _: &OwnedSession) -> CloseOutcome {
            outcome(self.confirm, self.evidence)
        }
    }

    #[test]
    fn only_complete_bound_receipts_confirm_exit() {
        use serde_json::json;
        let list = json!({"reports":[{"units":[
            {"id":"ours","generation":"g1","state":"ready"},
            {"id":"other","generation":"g2","state":"exited"}
        ]}]});
        assert_eq!(omp_target(&list, "ours").unwrap(), ("ready", "g1"));
        assert!(omp_target(&list, "absent").is_err());
        assert!(omp_target(
            &json!({"reports":[list["reports"][0],list["reports"][0]]}),
            "ours"
        )
        .is_err());
        let mut row = json!({"dispatchId":"d","terminalState":"released","state":"succeeded","liveness":"exited"});
        assert_eq!(worker_action(&row, "d").unwrap(), "closed");
        assert!(worker_action(&row, "other").is_err());
        row["liveness"] = json!("unverifiable");
        assert!(worker_action(&row, "d").is_err());
        row["liveness"] = json!("live");
        for state in ["retained", "release_pending", "release_unknown", "active"] {
            row["terminalState"] = json!(state);
            assert!(worker_action(&row, "d").is_err());
        }
        row["terminalState"] = json!("reclaimable");
        assert_eq!(worker_action(&row, "d").unwrap(), "worker-release");
        for bad in [
            Value::Null,
            json!({"ok":false}),
            json!([{"title":"unrelated"}]),
        ] {
            assert!(terminal_absent(&bad, "ours").is_err());
            assert!(claude_absent(&bad, "ours").is_err());
        }
        let mut terms = json!({"truncated":true,"totalCount":1,"terminals":[{"handle":"other"}]});
        assert!(terminal_absent(&terms, "ours").is_err());
        terms["truncated"] = json!(false);
        assert!(terminal_absent(&terms, "ours").unwrap());
        assert!(!terminal_absent(&terms, "other").unwrap());
        assert!(!claude_absent(&json!([{"sessionId":"ours"}]), "ours").unwrap());
        assert!(claude_absent(&json!([]), "ours").unwrap());
    }

    #[test]
    fn recorded_pid_requires_matching_handle_and_generation() -> Result<()> {
        let root = tempdir()?;
        let store = StateStore::new(root.path(), &[])?;
        let mut req = RegisterSession {
            run_id: "run".into(),
            task_id: 1,
            role: SessionRole::Worker,
            surface: SessionSurface::Pid,
            handle: "77".into(),
            pid: Some(78),
            pid_start_marker: None,
            keep_reason: None,
        };
        assert!(register_session(&store, req.clone()).is_err());
        req.handle = "078".into();
        assert!(register_session(&store, req.clone()).is_err());
        req.surface = SessionSurface::Claude;
        req.handle = "--all".into();
        req.pid = None;
        assert!(register_session(&store, req.clone()).is_err());
        req.handle = "cli-1".into();
        let mut row = register_session(&store, req.clone())?;
        row.surface = SessionSurface::Pid;
        row.handle = "1".into();
        row.pid = Some(1);
        assert!(!DefaultSessionCloser.observe_exit(&row).confirmed_closed);
        row.pid = Some(std::process::id());
        row.pid_start_marker = get_process_start_marker(std::process::id());
        assert!(!confirm_pid(&row).confirmed_closed);
        req.keep_reason = Some("different".into());
        assert!(register_session(&store, req).is_err());
        Ok(())
    }

    #[test]
    fn interrupted_sweep_observes_only_and_reuse_opens_a_new_session() -> Result<()> {
        let dir = tempdir()?;
        let store = StateStore::new(dir.path(), &[])?;
        let req = RegisterSession {
            run_id: "run".into(),
            task_id: 1,
            role: SessionRole::Worker,
            surface: SessionSurface::OrcaTerminal,
            handle: "term-1".into(),
            pid: None,
            pid_start_marker: None,
            keep_reason: None,
        };
        register_session(&store, req.clone())?;
        let mut closer = MockCloser {
            seen: RefCell::default(),
            confirm: false,
            evidence: "unknown",
        };
        assert_eq!(
            sweep_sessions(&store, "run", None, true, &closer)?.attempted,
            0
        );
        mark_reconciled(&store, "run", 1, "term-1")?;
        store
            .connect()?
            .execute("UPDATE owned_sessions SET state='closing'", [])?;
        assert_eq!(
            sweep_sessions(&store, "run", None, false, &closer)?.unconfirmed,
            1
        );
        closer.confirm = true;
        assert_eq!(
            sweep_sessions(&store, "run", None, false, &closer)?.closed,
            1
        );
        assert!(closer.seen.borrow().is_empty());
        assert!(check_sessions(&store, "run", true)?.passed);
        assert_eq!(register_session(&store, req)?.state, SessionState::Open);
        let gate = check_sessions(&store, "run", true)?;
        assert_eq!((gate.open_active_sessions, gate.closed_sessions), (1, 1));
        assert!(!gate.passed);
        Ok(())
    }

    #[test]
    fn register_reconcile_blocks_until_swept_and_confirmed() {
        let dir = tempdir().unwrap();
        let store = StateStore::new(dir.path(), &[]).unwrap();

        register_session(
            &store,
            RegisterSession {
                run_id: "run-1".into(),
                task_id: 1,
                role: SessionRole::Worker,
                surface: SessionSurface::OrcaWorker,
                handle: "disp-101".into(),
                pid: None,
                pid_start_marker: None,
                keep_reason: None,
            },
        )
        .unwrap();

        // While still open mid-run, non-final check passes, final gate blocks.
        assert!(check_sessions(&store, "run-1", false).unwrap().passed);
        assert!(!check_sessions(&store, "run-1", true).unwrap().passed);

        // Once reconciled (worker_done verified), even non-final check blocks until closed!
        assert_eq!(mark_reconciled(&store, "run-1", 1, "disp-101").unwrap(), 1);
        let blocked = check_sessions(&store, "run-1", false).unwrap();
        assert!(!blocked.passed);
        assert_eq!(blocked.open_completed_sessions, 1);

        let closer = MockCloser {
            seen: RefCell::new(Vec::new()),
            confirm: true,
            evidence: "orca_worker_confirmed:released",
        };
        let report = sweep_sessions(&store, "run-1", Some(1), false, &closer).unwrap();
        assert_eq!(report.closed, 1);
        assert_eq!(report.unconfirmed, 0);
        assert_eq!(*closer.seen.borrow(), vec!["orca-worker:disp-101"]);

        let final_check = check_sessions(&store, "run-1", true).unwrap();
        assert!(final_check.passed);
        assert_eq!(final_check.closed_sessions, 1);
    }

    #[test]
    fn unconfirmed_exit_stays_blocking_and_never_fabricates_closed() {
        let dir = tempdir().unwrap();
        let store = StateStore::new(dir.path(), &[]).unwrap();
        register_session(
            &store,
            RegisterSession {
                run_id: "run-2".into(),
                task_id: 1,
                role: SessionRole::Worker,
                surface: SessionSurface::OrcaWorker,
                handle: "disp-pending".into(),
                pid: None,
                pid_start_marker: None,
                keep_reason: None,
            },
        )
        .unwrap();
        mark_reconciled(&store, "run-2", 1, "disp-pending").unwrap();

        let pending = MockCloser {
            seen: RefCell::new(Vec::new()),
            confirm: false,
            evidence: "orca_worker_release_pending",
        };
        let sweep = sweep_sessions(&store, "run-2", None, false, &pending).unwrap();
        assert_eq!(sweep.closed, 0);
        assert_eq!(sweep.unconfirmed, 1);

        let check = check_sessions(&store, "run-2", false).unwrap();
        assert!(!check.passed);
        assert_eq!(check.unconfirmed_exits, 1);
    }

    #[test]
    fn keep_reason_skipped_mid_run_and_other_runs_never_touched() {
        let dir = tempdir().unwrap();
        let store = StateStore::new(dir.path(), &[]).unwrap();
        register_session(
            &store,
            RegisterSession {
                run_id: "run-a".into(),
                task_id: 1,
                role: SessionRole::Worker,
                surface: SessionSurface::OrcaTerminal,
                handle: "term-kept".into(),
                pid: None,
                pid_start_marker: None,
                keep_reason: Some("awaiting_user_clearance".into()),
            },
        )
        .unwrap();
        register_session(
            &store,
            RegisterSession {
                run_id: "run-b".into(),
                task_id: 1,
                role: SessionRole::Worker,
                surface: SessionSurface::OrcaTerminal,
                handle: "term-other-run".into(),
                pid: None,
                pid_start_marker: None,
                keep_reason: None,
            },
        )
        .unwrap();
        mark_reconciled(&store, "run-a", 1, "term-kept").unwrap();
        mark_reconciled(&store, "run-b", 1, "term-other-run").unwrap();

        let closer = MockCloser {
            seen: RefCell::new(Vec::new()),
            confirm: true,
            evidence: "orca_terminal_confirmed_absent",
        };
        let mid = sweep_sessions(&store, "run-a", None, false, &closer).unwrap();
        assert_eq!(mid.attempted, 0);
        assert_eq!(mid.skipped_kept, 1);

        // Final sweep on run-a closes its kept session but NEVER touches run-b.
        let final_sweep = sweep_sessions(&store, "run-a", None, true, &closer).unwrap();
        assert_eq!(final_sweep.closed, 1);
        assert_eq!(*closer.seen.borrow(), vec!["orca-terminal:term-kept"]);
        assert!(!check_sessions(&store, "run-b", false).unwrap().passed);
    }

    #[test]
    fn arrival_during_close_cannot_signal_twice_or_replace_ownership() -> Result<()> {
        let temp = tempdir()?;
        let store = StateStore::new(temp.path(), &[])?;
        let req = RegisterSession {
            run_id: "run".into(),
            task_id: 1,
            role: SessionRole::Worker,
            surface: SessionSurface::OrcaWorker,
            handle: "dispatch-1".into(),
            pid: None,
            pid_start_marker: None,
            keep_reason: None,
        };
        register_session(&store, req.clone())?;
        mark_reconciled(&store, "run", 1, "dispatch-1")?;
        let lease = store.manager_lock("session-sweep:run")?;
        let closer = MockCloser {
            seen: RefCell::default(),
            confirm: true,
            evidence: "closed",
        };
        assert!(sweep_sessions(&store, "run", None, false, &closer).is_err());
        assert!(closer.seen.borrow().is_empty());
        let mut other = req;
        other.run_id = "other".into();
        assert!(register_session(&store, other).is_err());
        drop(lease);
        assert_eq!(
            sweep_sessions(&store, "run", None, false, &closer)?.closed,
            1
        );
        assert_eq!(
            sweep_sessions(&store, "run", None, false, &closer)?.attempted,
            0
        );
        assert_eq!(*closer.seen.borrow(), vec!["orca-worker:dispatch-1"]);
        Ok(())
    }

    #[test]
    fn live_os_child_pid_is_swept_and_confirmed_exited() {
        let dir = tempdir().unwrap();
        let store = StateStore::new(dir.path(), &[]).unwrap();
        let binary = if cfg!(windows) {
            "more.com"
        } else {
            "/bin/cat"
        };
        let mut child = Command::new(binary)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        let _stdin = child.stdin.take().unwrap();

        let session = register_session(
            &store,
            RegisterSession {
                run_id: "run-live-pid".into(),
                task_id: 1,
                role: SessionRole::Worker,
                surface: SessionSurface::Pid,
                handle: pid.to_string(),
                pid: Some(pid),
                pid_start_marker: None,
                keep_reason: None,
            },
        )
        .unwrap();
        assert!(session.pid_start_marker.is_some());
        let mut surface = RegisterSession {
            run_id: "run-surface".into(),
            task_id: 2,
            role: SessionRole::Worker,
            surface: SessionSurface::OrcaTerminal,
            handle: "test-terminal".into(),
            pid: Some(pid),
            pid_start_marker: session.pid_start_marker.clone(),
            keep_reason: None,
        };
        assert!(register_session(&store, surface.clone()).is_err());
        surface.run_id = session.run_id.clone();
        register_session(&store, surface).unwrap();
        mark_reconciled(&store, "run-live-pid", 2, "test-terminal").unwrap();
        let closer = MockCloser {
            seen: RefCell::default(),
            confirm: true,
            evidence: "absent",
        };
        let held = sweep_sessions(&store, "run-live-pid", Some(2), false, &closer).unwrap();
        assert_eq!(held.unconfirmed, 1);
        assert!(!check_sessions(&store, "run-live-pid", true).unwrap().passed);
        mark_reconciled(&store, "run-live-pid", 1, &session.handle).unwrap();
        assert!(
            !check_sessions(&store, "run-live-pid", false)
                .unwrap()
                .passed
        );

        let reaper = std::thread::spawn(move || {
            let _ = child.wait_timeout(Duration::from_secs(5));
        });
        let report = sweep_sessions(
            &store,
            "run-live-pid",
            Some(1),
            false,
            &DefaultSessionCloser,
        )
        .unwrap();
        reaper.join().unwrap();
        assert_eq!(report.closed, 1, "{report:?}");
        let confirmed = sweep_sessions(&store, "run-live-pid", Some(2), false, &closer).unwrap();
        assert_eq!(confirmed.closed, 1);
        assert!(check_sessions(&store, "run-live-pid", true).unwrap().passed);
        assert_eq!(*closer.seen.borrow(), vec!["orca-terminal:test-terminal"]);
    }
}
