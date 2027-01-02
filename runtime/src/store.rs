//! External SQLite WAL store. Acquire the write lock before reading an epoch or
//! allocating an ID, and persist the event and all its effects in the same commit.
use crate::models::*;
use crate::rework::Finding;
mod archive;
mod decision_controls;
mod evidence;
mod failure_history;
mod limits;
#[cfg(test)]
mod properties;
#[cfg(test)]
pub(crate) mod testing;
pub use limits::RunLimits;
mod metrics;
mod retry;
pub(crate) use retry::{FailureClass, RetryPlan};
mod waits;
use anyhow::{ensure, Context, Result};
use rusqlite::{
    params, Connection, OpenFlags, OptionalExtension, Params, Row, TransactionBehavior,
};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::env;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use wait_timeout::ChildExt;

pub const DEFAULT_DB_FILENAME: &str = "chaldea-runtime.sqlite3";

pub struct WorkflowApproval<'a> {
    pub sha256: &'a str,
    pub resume_only: bool,
    pub clean_baseline: bool,
}
#[derive(Debug, PartialEq)]
pub(crate) enum Wake {
    Changed,
    Timer,
    Held(String),
}

pub const MAX_REVIEW_ROUNDS: i64 = 3;
pub const MAX_CONSECUTIVE_FAILURES: i64 = 3;
const SCHEMA: &str = include_str!("../chaldea_runtime/schema.sql");
const SQLITE_SUFFIXES: [&str; 4] = ["", "-wal", "-shm", "-journal"];

pub(crate) fn has_table(conn: &Connection, name: &str) -> Result<bool> {
    Ok(conn
        .prepare("SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?")?
        .exists([name])?)
}

fn validate_payload(payload: &Value) -> Result<()> {
    ensure!(
        payload.is_object()
            && ["usage", "findings", "launchRev"]
                .iter()
                .all(|k| payload.get(*k).is_none()),
        "Expected action object without reserved runtime fields"
    );
    Ok(())
}

fn sqlite_path(db: &Path, suffix: &str) -> PathBuf {
    let mut path = db.as_os_str().to_owned();
    path.push(suffix);
    path.into()
}

pub fn utc_now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, true)
}

pub fn default_state_dir() -> PathBuf {
    let home = || env::home_dir().expect("Cannot determine the user's home directory");
    if cfg!(windows) {
        env::var_os("LOCALAPPDATA")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join("AppData/Local"))
            .join("chaldea/state")
    } else {
        env::var_os("XDG_STATE_HOME")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".local/state"))
            .join("chaldea")
    }
}

fn absolute(path: &Path) -> Result<PathBuf> {
    let expanded = match path.strip_prefix("~") {
        Ok(rest) => env::home_dir()
            .context("Cannot expand home directory")?
            .join(rest),
        Err(_) => path.to_owned(),
    };
    Ok(std::path::absolute(expanded)?)
}

// Resolve the existing prefix even when the state directory has not been created yet.
pub(crate) fn resolve(path: &Path) -> Result<PathBuf> {
    let absolute = absolute(path)?;
    for prefix in absolute.ancestors() {
        match fs::canonicalize(prefix) {
            Ok(mut resolved) => {
                for part in absolute.strip_prefix(prefix)?.components() {
                    match part {
                        Component::ParentDir => {
                            resolved.pop();
                        }
                        Component::Normal(name) => resolved.push(name),
                        _ => {}
                    }
                }
                #[cfg(windows)]
                if let Some(raw) = resolved.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
                    if let Some(unc) = raw.strip_prefix(r"UNC\") {
                        return Ok(PathBuf::from(format!(r"\\{unc}")));
                    }
                    if Path::new(raw).is_absolute() {
                        return Ok(PathBuf::from(raw));
                    }
                }
                return Ok(resolved);
            }
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(StatePathSecurityError(format!("Cannot resolve path: {}", path.display())).into())
}

pub(crate) fn is_link(path: &Path) -> Result<bool> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err.into()),
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Ok(true);
        }
    }
    Ok(meta.file_type().is_symlink())
}

fn reject_link_ancestors(path: &Path) -> Result<()> {
    for ancestor in path.ancestors() {
        #[cfg(target_os = "macos")]
        if [Path::new("/var"), Path::new("/tmp"), Path::new("/etc")].contains(&ancestor) {
            continue;
        }
        ensure!(
            !is_link(ancestor)?,
            StatePathSecurityError(format!(
                "State directory must not traverse symlinks or junctions: {}",
                path.display()
            ))
        );
    }
    Ok(())
}

pub fn resolve_git_common_root(worktree: &Path) -> Option<PathBuf> {
    git_common_root(worktree, false)
}

fn git_common_root(worktree: &Path, require_root: bool) -> Option<PathBuf> {
    let mut git = crate::disk_gate::git_command();
    git.arg("rev-parse");
    if require_root {
        git.args(["--is-inside-work-tree", "--show-prefix"]);
    }
    let mut git = git
        .arg("--git-common-dir")
        .current_dir(worktree)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    match git.wait_timeout(Duration::from_secs(10)) {
        Ok(Some(status)) if status.success() => {}
        Ok(Some(_)) => return None,
        Ok(None) | Err(_) => {
            let _ = git.kill();
            let _ = git.wait();
            return None;
        }
    }
    let output = git.wait_with_output().ok()?;
    let raw = std::str::from_utf8(&output.stdout).ok()?;
    let raw = if require_root {
        raw.strip_prefix("true\r\n\r\n")
            .or_else(|| raw.strip_prefix("true\n\n"))?
    } else {
        raw
    }
    .trim();
    if raw.is_empty() {
        return None;
    }
    let common = resolve(&worktree.join(raw)).ok()?;
    if common.file_name()? == ".git" {
        Some(common.parent()?.to_owned())
    } else {
        Some(common)
    }
}

/// Preview the same host and project floors as turn admission without reserving a slot.
pub fn resource_preflight(
    worktree: &Path,
    role: &str,
    settings: Option<(&Path, &Path)>,
) -> Result<Value> {
    let project = validate_state_dir(worktree, &[])?;
    ensure!(project.is_dir(), "Missing worktree");
    let limits = if let Some((global, host)) = settings {
        let repo = git_common_root(&project, true).context("Expected a Git worktree root")?;
        let (host, mut view) = effective_settings(global, host, &repo, &project)?;
        Some(crate::resources::Limits::take(host, &mut view, &project))
    } else {
        None
    };
    crate::resources::preview(limits.as_ref(), role, &project)
}

fn effective_settings(
    global: &Path,
    host: &Path,
    repo: &Path,
    project: &Path,
) -> Result<(PathBuf, chaldea_settings::Resolved)> {
    use chaldea_settings::{Document, Roots, Scope, Snapshot};
    let (global, host) = settings_roots(global, host, repo, project)?;
    let snapshot = Snapshot::load(Roots {
        global: &global,
        host: &host,
        project: Some(project),
    })?;
    Ok((host, snapshot.effective(&Document::empty(Scope::Session))?))
}

fn settings_roots(
    global: &Path,
    host: &Path,
    repo: &Path,
    worktree: &Path,
) -> Result<(PathBuf, PathBuf)> {
    for root in [global, host] {
        ensure!(
            root.is_absolute() && root.is_dir(),
            "Settings require existing absolute directories"
        );
    }
    let global = validate_state_dir(global, &[repo, worktree])?;
    let host = validate_state_dir(host, &[repo, worktree, &global])?;
    validate_state_dir(&global, &[&host])?;
    validate_state_dir(&host.join(crate::resources::LEDGER), &[repo, worktree])?;
    Ok((global, host))
}

pub fn validate_state_dir(state_dir: &Path, forbidden_roots: &[&Path]) -> Result<PathBuf> {
    let expanded = absolute(state_dir)?;
    reject_link_ancestors(&expanded)?;
    let resolved = resolve(&expanded)?;
    for &root in forbidden_roots {
        let root = resolve(root)?;
        let common = if root.is_dir() {
            resolve_git_common_root(&root)
        } else {
            None
        };
        for forbidden in std::iter::once(&root).chain(common.as_ref()) {
            #[cfg(windows)]
            let inside = Path::new(&resolved.to_string_lossy().to_lowercase())
                .starts_with(forbidden.to_string_lossy().to_lowercase());
            #[cfg(not(windows))]
            let inside = resolved.starts_with(forbidden);
            ensure!(
                !inside,
                StatePathSecurityError(format!(
                    "State directory {} must reside outside worker-writable root {}",
                    resolved.display(),
                    forbidden.display()
                ))
            );
        }
    }
    Ok(resolved)
}

#[derive(Debug, Clone)]
pub struct StateStore {
    pub state_dir: PathBuf,
    pub db_path: PathBuf,
}

#[derive(Debug)]
#[must_use = "hold the lease until the protected operation finishes"]
pub struct Lease(fs::File);

impl Lease {
    fn try_shared(file: fs::File) -> Result<Option<Self>> {
        match file.try_lock_shared() {
            Ok(()) => Ok(Some(Self(file))),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(fs::TryLockError::Error(e)) => Err(e.into()),
        }
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        // A concurrent fork can retain the open file description until exec.
        let _ = self.0.unlock();
    }
}

fn json_column<T: DeserializeOwned>(row: &Row<'_>, name: &str) -> rusqlite::Result<T> {
    let index = row.as_ref().column_index(name)?;
    let text = row.get_ref(index)?.as_str().map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, Box::new(e))
    })?;
    serde_json::from_str(text).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn run_row(row: &Row<'_>) -> rusqlite::Result<RunRecord> {
    Ok(RunRecord {
        run_id: row.get("run_id")?,
        repo_root: row.get("repo_root")?,
        worktree_path: row.get("worktree_path")?,
        base_rev: row.get("base_rev")?,
        budget_max_turns: row.get("budget_max_turns")?,
        budget_max_usd: row.get("budget_max_usd")?,
        turns_used: row.get("turns_used")?,
        cost_usd: row.get("cost_usd")?,
        status: row.get("status")?,
        owner_epoch: row.get("owner_epoch")?,
        owner_id: row.get("owner_id")?,
        lease_heartbeat_at: row.get("lease_heartbeat_at")?,
        active_writer_attempt_id: row.get("active_writer_attempt_id")?,
        active_writer_task_id: row.get("active_writer_task_id")?,
        completions: row.get("completions")?,
        orca_attached: row.get("orca_attached")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

fn task_row(row: &Row<'_>) -> rusqlite::Result<TaskRecord> {
    Ok(TaskRecord {
        run_id: row.get("run_id")?,
        task_id: row.get("task_id")?,
        title: row.get("title")?,
        spec: row.get("spec")?,
        allowed_paths: json_column(row, "allowed_paths_json")?,
        dod_commands: json_column(row, "dod_commands_json")?,
        depends_on: json_column(row, "depends_on_json")?,
        status: row.get("status")?,
        review_round: row.get("review_round")?,
        consecutive_failures: row.get("consecutive_failures")?,
        last_failure_sig: row.get("last_failure_sig")?,
        reported_rev: row.get("reported_rev")?,
        verified_rev: row.get("verified_rev")?,
        pass_rev: row.get("pass_rev")?,
        worker_fallback_active: row.get("worker_fallback_active")?,
        reviewer_fallback_active: row.get("reviewer_fallback_active")?,
        pre_block_status: row.get("pre_block_status")?,
    })
}

fn outbox_row(row: &Row<'_>) -> rusqlite::Result<OutboxRecord> {
    Ok(OutboxRecord {
        run_id: row.get("run_id")?,
        action_id: row.get("action_id")?,
        task_id: row.get("task_id")?,
        kind: row.get("kind")?,
        epoch: row.get("epoch")?,
        status: row.get("status")?,
        payload: json_column(row, "payload_json")?,
        attempt_id: row.get("attempt_id")?,
        external_session_id: row.get("external_session_id")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

fn attempt_row(row: &Row<'_>) -> rusqlite::Result<AttemptRecord> {
    Ok(AttemptRecord {
        run_id: row.get("run_id")?,
        attempt_id: row.get("attempt_id")?,
        task_id: row.get("task_id")?,
        action_id: row.get("action_id")?,
        role: row.get("role")?,
        harness: row.get("harness")?,
        model: row.get("model")?,
        effort: row.get("effort")?,
        session_id: row.get("session_id")?,
        pid: row.get("pid")?,
        pid_start_time: row.get("pid_start_time")?,
        status: row.get("status")?,
        exit_code: row.get("exit_code")?,
        outcome: row.get("outcome")?,
        report_path: row.get("report_path")?,
        started_at: row.get("started_at")?,
        ended_at: row.get("ended_at")?,
    })
}

fn decision_row(row: &Row<'_>) -> rusqlite::Result<DecisionRecord> {
    Ok(DecisionRecord {
        decision_id: row.get("decision_id")?,
        run_id: row.get("run_id")?,
        task_id: row.get("task_id")?,
        status: row.get("status")?,
        role: row.get("role")?,
        requested_permission: row.get("requested_permission")?,
        target: row.get("target")?,
        reason: row.get("reason")?,
        resolution_note: row.get("resolution_note")?,
        created_at: row.get("created_at")?,
        resolved_at: row.get("resolved_at")?,
    })
}

fn run(conn: &Connection, id: &str) -> Result<RunRecord> {
    Ok(conn
        .query_row("SELECT * FROM runs WHERE run_id=?", [id], run_row)
        .optional()?
        .ok_or_else(|| InvariantViolationError(format!("Unknown run_id: {id}")))?)
}

pub(crate) fn verification_marker(state: &Path, run: &RunRecord) -> PathBuf {
    use sha2::{Digest, Sha256};
    let path = &run.worktree_path;
    #[cfg(windows)]
    let path = path.to_ascii_lowercase();
    state.join(format!("dod-{:x}", Sha256::digest(path.as_bytes())))
}

// Outbox confirmation precedes disk observation. Only the attempt receipt ends a review,
// even when cancellation or a manager restart has stopped scheduling the run.
fn worktree_conflict(
    state: &Path,
    conn: &Connection,
    run: &RunRecord,
    kind: ActionKind,
    tid: i64,
) -> Result<Option<String>> {
    if verification_marker(state, run).try_exists()? {
        return Ok(Some("Worktree has an in-flight DoD command".into()));
    }
    let mut occupants = conn.prepare(
        "SELECT run_id,worktree_path,active_writer_attempt_id FROM runs
         WHERE active_writer_attempt_id IS NOT NULL
         UNION ALL
         SELECT a.run_id,r.worktree_path,a.attempt_id FROM attempts a JOIN runs r USING(run_id)
         WHERE a.role='reviewer' AND a.status IN ('reserved','starting','sending','dispatched')
           AND (? OR (a.run_id=? AND a.task_id=?))",
    )?;
    let mut rows = occupants.query((kind == ActionKind::WorkerTurn, &run.run_id, tid))?;
    let worktree = resolve(Path::new(&run.worktree_path))?;
    while let Some(row) = rows.next()? {
        let other = resolve(Path::new(row.get_ref(1)?.as_str()?))?;
        #[cfg(windows)]
        let same = worktree.as_os_str().eq_ignore_ascii_case(other.as_os_str());
        #[cfg(not(windows))]
        let same = worktree == other;
        if same {
            return Ok(Some(format!(
                "Worktree occupied by run {} attempt {}",
                row.get_ref(0)?.as_str()?,
                row.get::<_, i64>(2)?
            )));
        }
    }
    Ok(None)
}

fn task(conn: &Connection, id: &str, tid: i64) -> Result<TaskRecord> {
    Ok(conn
        .query_row(
            "SELECT * FROM tasks WHERE run_id=? AND task_id=?",
            (id, tid),
            task_row,
        )
        .optional()?
        .ok_or_else(|| InvariantViolationError(format!("Unknown task {tid} in run {id}")))?)
}

fn action(conn: &Connection, id: &str, aid: i64) -> Result<OutboxRecord> {
    Ok(conn
        .query_row(
            "SELECT * FROM outbox_actions WHERE run_id=? AND action_id=?",
            (id, aid),
            outbox_row,
        )
        .optional()?
        .ok_or_else(|| InvariantViolationError(format!("Unknown action_id {aid}")))?)
}

fn trace(
    conn: &Connection,
    run: &RunRecord,
    actor: &str,
    event: &str,
    mut fields: Value,
) -> Result<()> {
    fields["from"] = actor.into();
    fields["ev"] = event.into();
    fields["claim"] = run.status.as_str().into();
    conn.execute(
        "INSERT INTO trace_events (run_id, actor, ev, event_json, claim_status, created_at)
        VALUES (?, ?, ?, ?, ?, ?)",
        (
            &run.run_id,
            actor,
            event,
            fields.to_string(),
            run.status,
            utc_now(),
        ),
    )?;
    Ok(())
}

pub(crate) fn ready_for_kind(status: TaskStatus, kind: ActionKind) -> bool {
    match kind {
        ActionKind::WorkerTurn => status == TaskStatus::Ready,
        ActionKind::ReviewerTurn => status == TaskStatus::Verified,
        ActionKind::CoordinatorTurn => !matches!(
            status,
            TaskStatus::BlockedDecision | TaskStatus::Done | TaskStatus::Rejected
        ),
    }
}

// Run status may change during enqueue. Use it for the enclosing delivery's claim,
// without emitting a second scheduleAction event for an atomic receive + schedule.
fn enqueue(
    conn: &Connection,
    run: &mut RunRecord,
    tid: i64,
    kind: ActionKind,
    action_id: Option<i64>,
    payload: Option<Value>,
    standalone: bool,
) -> Result<Option<OutboxRecord>> {
    if run.status != RunStatus::Active {
        return Ok(None);
    }
    let id = run.run_id.as_str();
    let role = match kind {
        ActionKind::WorkerTurn => "worker",
        ActionKind::ReviewerTurn => "reviewer",
        ActionKind::CoordinatorTurn => "coordinator",
    };
    if waits::waiting(conn, id, tid)? || limits::stop(conn, id, Some((tid, role)))?.is_some() {
        return Ok(None);
    }
    if kind == ActionKind::WorkerTurn
        && task(conn, id, tid)?.pre_block_status.as_deref() == Some("verification")
    {
        return Ok(None);
    }
    let aid = if let Some(aid) = action_id {
        if conn
            .prepare("SELECT 1 FROM outbox_actions WHERE run_id=? AND action_id=?")?
            .exists((id, aid))?
        {
            return Ok(None);
        }
        aid
    } else {
        conn.query_row(
            "SELECT COALESCE(MAX(action_id), 0)+1 FROM outbox_actions WHERE run_id=?",
            [id],
            |r| r.get(0),
        )?
    };
    if conn.prepare("SELECT 1 FROM outbox_actions WHERE run_id=? AND task_id=? AND status IN ('dispatchedUnknown','reconcileHold')")?.exists((id, tid))? {
        return Ok(None);
    }
    let now = utc_now();
    let turns_exhausted = run.turns_used >= run.budget_max_turns;
    let result =
        if turns_exhausted || (run.budget_max_usd > 0.0 && run.cost_usd >= run.budget_max_usd) {
            run.status = RunStatus::BudgetExhausted;
            None
        } else {
            let status = conn
                .query_row(
                    "SELECT status FROM tasks WHERE run_id=? AND task_id=?",
                    (id, tid),
                    |r| r.get(0),
                )
                .optional()?;
            if !status.is_some_and(|s| ready_for_kind(s, kind)) {
                return Ok(None);
            }
            if kind == ActionKind::ReviewerTurn {
                if crate::session_ledger::sessions_block(conn, id, false)? {
                    return Ok(None);
                }
                evidence::require_review(conn, run, tid)?;
            }
            let payload = payload.unwrap_or_else(|| json!({}));
            validate_payload(&payload)?;
            let action = conn.query_row(
                "INSERT INTO outbox_actions
            (run_id,action_id,task_id,kind,epoch,status,payload_json,created_at,updated_at)
            VALUES (?1,?2,?3,?4,?5,'prepared',?6,?7,?7) RETURNING *",
                (
                    id,
                    aid,
                    tid,
                    kind,
                    run.owner_epoch,
                    payload.to_string(),
                    &now,
                ),
                outbox_row,
            )?;
            run.turns_used += 1;
            if run.turns_used >= run.budget_max_turns {
                run.status = RunStatus::BudgetExhausted;
            }
            Some(action)
        };
    conn.execute(
        "UPDATE runs SET turns_used=?,status=?,updated_at=? WHERE run_id=?",
        (run.turns_used, run.status, now, id),
    )?;
    if standalone && (result.is_some() || turns_exhausted) {
        trace(
            conn,
            run,
            "manager",
            "scheduleAction",
            json!({"epoch":run.owner_epoch,"actionId":aid,"taskId":tid,"kind":kind}),
        )?;
    }
    Ok(result)
}

impl StateStore {
    pub fn new(state_dir: &Path, forbidden_roots: &[&Path]) -> Result<Self> {
        Self::open(state_dir, forbidden_roots, DEFAULT_DB_FILENAME, true)
    }

    pub fn open(
        state_dir: &Path,
        forbidden_roots: &[&Path],
        db_filename: &str,
        create_if_missing: bool,
    ) -> Result<Self> {
        let store = Self::prepare(state_dir, forbidden_roots, db_filename, create_if_missing)?;
        if create_if_missing {
            store.initialize()?;
        }
        Ok(store)
    }

    /// Keep WAL sidecars alive across ticks. Otherwise the last short-lived
    /// connection can delete them while another launcher or status reader opens them.
    pub fn open_workflow(
        state_dir: &Path,
        forbidden_roots: &[&Path],
        resume_only: bool,
    ) -> Result<(Self, impl Drop)> {
        let store = Self::prepare(
            state_dir,
            forbidden_roots,
            DEFAULT_DB_FILENAME,
            !resume_only,
        )?;
        let wal = if resume_only {
            store.connect()?
        } else {
            store.initialize()?
        };
        Ok((store, wal))
    }

    fn prepare(
        state_dir: &Path,
        forbidden_roots: &[&Path],
        db_filename: &str,
        create_if_missing: bool,
    ) -> Result<Self> {
        ensure!(
            !db_filename.contains(['/', '\\', '\0'])
                && Path::new(db_filename).file_name() == Some(db_filename.as_ref())
                && !(cfg!(windows)
                    && (db_filename.contains(':') || db_filename.ends_with([' ', '.']))),
            StatePathSecurityError(format!("Invalid database filename: {db_filename:?}"))
        );
        let state_dir = validate_state_dir(state_dir, forbidden_roots)?;
        let store = Self {
            db_path: state_dir.join(db_filename),
            state_dir,
        };
        if !create_if_missing {
            store.check_paths()?;
            ensure!(
                store.db_path.is_file(),
                InvariantViolationError(format!(
                    "State database does not exist: {}",
                    store.db_path.display()
                ))
            );
            return Ok(store);
        }
        fs::create_dir_all(&store.state_dir)?;
        Ok(store)
    }

    fn initialize(&self) -> Result<Connection> {
        // Two first launches must not race the initial transition to WAL.
        let _schema = self.entry_lock("schema")?;
        self.check_paths()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.state_dir, fs::Permissions::from_mode(0o700))?;
        }
        let conn = self.connect_with_flags(OpenFlags::SQLITE_OPEN_CREATE)?;
        conn.execute_batch(SCHEMA)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.db_path, fs::Permissions::from_mode(0o600))?;
        }
        Ok(conn)
    }

    fn check_paths(&self) -> Result<()> {
        reject_link_ancestors(&self.state_dir)?;
        for suffix in SQLITE_SUFFIXES {
            let path = sqlite_path(&self.db_path, suffix);
            ensure!(
                !is_link(&path).with_context(|| format!("Cannot inspect {}", path.display()))?,
                StatePathSecurityError(format!(
                    "SQLite file must not be a symlink/junction: {}",
                    path.display()
                ))
            );
        }
        Ok(())
    }

    pub(crate) fn trace_destination(&self, output: &Path) -> Result<PathBuf> {
        self.check_paths()?;
        let protected = SQLITE_SUFFIXES.map(|suffix| sqlite_path(&self.db_path, suffix));
        let path = validate_state_dir(
            &std::path::absolute(output)?,
            &protected.each_ref().map(PathBuf::as_path),
        )?;
        reject_link_ancestors(&path)?;
        Ok(path)
    }

    // Even a read-only SQLite open can create or update -shm, while immutable=1
    // ignores committed WAL frames. Let SQLite rebuild its index on a private copy.
    pub(crate) fn inspect<T>(&self, read: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        self.check_paths()?;
        #[cfg(unix)]
        let dir = {
            use std::os::unix::fs::PermissionsExt;
            tempfile::Builder::new()
                .permissions(fs::Permissions::from_mode(0o700))
                .tempdir()?
        };
        #[cfg(not(unix))]
        let dir = tempfile::tempdir()?;
        let db = resolve(dir.path())?.join("state");
        // Capture the WAL before the main file. The last manager may checkpoint
        // and unlink it during observation; never pair a pre-checkpoint DB with no WAL.
        for suffix in ["-wal", "-journal", ""] {
            let source = sqlite_path(&self.db_path, suffix);
            let copy = || -> Result<()> {
                ensure!(
                    fs::symlink_metadata(&source)?.is_file(),
                    StatePathSecurityError(format!(
                        "Not a regular SQLite file: {}",
                        source.display()
                    ))
                );
                fs::copy(&source, sqlite_path(&db, suffix))?;
                Ok(())
            };
            if let Err(error) = copy() {
                if !suffix.is_empty()
                    && error
                        .downcast_ref::<std::io::Error>()
                        .is_some_and(|e| e.kind() == ErrorKind::NotFound)
                {
                    continue;
                }
                return Err(error);
            }
        }
        let conn = Connection::open_with_flags(
            db,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        read(&conn)
    }

    pub fn validate_run_isolation(
        &self,
        run_id: &str,
        extra_forbidden_roots: &[&Path],
    ) -> Result<RunRecord> {
        let run = self.inspect(|conn| run(conn, run_id))?;
        let mut roots = vec![Path::new(&run.repo_root), Path::new(&run.worktree_path)];
        roots.extend_from_slice(extra_forbidden_roots);
        validate_state_dir(&self.state_dir, &roots)?;
        self.check_paths()?;
        Ok(run)
    }

    fn connect_with_flags(&self, flags: OpenFlags) -> Result<Connection> {
        self.check_paths()?;
        let conn = Connection::open_with_flags(
            &self.db_path,
            flags
                | OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        conn.busy_timeout(Duration::from_secs(30))?;
        conn.execute_batch(
            "PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL;",
        )?;
        Ok(conn)
    }

    pub(crate) fn connect(&self) -> Result<Connection> {
        self.connect_with_flags(OpenFlags::empty())
    }

    pub(crate) fn transaction<T>(
        &self,
        change: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<T> {
        let mut conn = self.connect()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let result = change(&tx)?;
        tx.commit()?;
        Ok(result)
    }

    fn mutate<T>(
        &self,
        id: &str,
        epoch: Option<i64>,
        change: impl FnOnce(&Connection, RunRecord) -> Result<T>,
    ) -> Result<T> {
        self.transaction(|conn| {
            let current = run(conn, id)?;
            if let Some(epoch) = epoch {
                ensure!(
                    epoch == current.owner_epoch,
                    StaleEpochError(format!(
                        "Stale epoch {epoch} for run {id} (current epoch {})",
                        current.owner_epoch
                    ))
                );
            }
            change(conn, current)
        })
    }

    pub(crate) fn settings(
        &self,
        run: &RunRecord,
    ) -> Result<Option<(PathBuf, chaldea_settings::Resolved)>> {
        Self::settings_for(&self.connect()?, run)
    }

    fn settings_for(
        conn: &Connection,
        run: &RunRecord,
    ) -> Result<Option<(PathBuf, chaldea_settings::Resolved)>> {
        // Existing pre-settings stores can be opened without a schema migration.
        if !conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='run_settings')",
            [],
            |row| row.get::<_, bool>(0),
        )? {
            return Ok(None);
        }
        let roots = conn
            .query_row(
                "SELECT global_root,host_root FROM run_settings WHERE run_id=?",
                [&run.run_id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?;
        let Some((global, host)) = roots else {
            return Ok(None);
        };
        effective_settings(
            Path::new(&global),
            Path::new(&host),
            Path::new(&run.repo_root),
            Path::new(&run.worktree_path),
        )
        .map(Some)
    }

    fn manager_path(&self, id: &str) -> PathBuf {
        use sha2::{Digest, Sha256};
        self.state_dir
            .join(format!("manager-{:x}.lock", Sha256::digest(id.as_bytes())))
    }

    fn open_lock(path: PathBuf) -> Result<fs::File> {
        reject_link_ancestors(&path)?;
        Ok(fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?)
    }

    /// Serialize short handoffs only. Never wait for a running manager to exit.
    pub fn entry_lock(&self, id: &str) -> Result<Lease> {
        let file = Self::open_lock(self.manager_path(id).with_extension("entry"))?;
        file.lock()?;
        Ok(Lease(file))
    }

    // The OS releases this lock on exit. A clock or a quiet model cannot prove death.
    pub fn manager_lock(&self, id: &str) -> Result<Lease> {
        let file = Self::open_lock(self.manager_path(id))?;
        file.try_lock()
            .context("Cannot claim manager lock; another supervisor may be active")?;
        Ok(Lease(file))
    }

    pub fn manager_present(&self, id: &str) -> Result<bool> {
        let path = self.manager_path(id);
        reject_link_ancestors(&path)?;
        let file = match fs::File::open(path) {
            Ok(file) => file,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(false),
            Err(err) => return Err(err.into()),
        };
        Ok(Lease::try_shared(file)?.is_none())
    }

    pub fn create_run(
        &self,
        run_id: &str,
        repo_root: &Path,
        worktree_path: &Path,
        base_rev: &str,
        tasks: &[TaskSpec],
        budget_max_turns: i64,
        budget_max_usd: f64,
        owner_id: &str,
        settings: Option<(&Path, &Path)>,
    ) -> Result<RunRecord> {
        self.create_limited_run(
            run_id,
            repo_root,
            worktree_path,
            base_rev,
            tasks,
            budget_max_turns,
            budget_max_usd,
            owner_id,
            settings,
            RunLimits::default(),
        )
    }

    pub fn create_limited_run(
        &self,
        run_id: &str,
        repo_root: &Path,
        worktree_path: &Path,
        base_rev: &str,
        tasks: &[TaskSpec],
        budget_max_turns: i64,
        budget_max_usd: f64,
        owner_id: &str,
        settings: Option<(&Path, &Path)>,
        limits: RunLimits,
    ) -> Result<RunRecord> {
        self.admit_run(
            run_id,
            repo_root,
            worktree_path,
            base_rev,
            tasks,
            budget_max_turns,
            budget_max_usd,
            owner_id,
            settings,
            limits,
            None,
        )
        .map(|(run, _)| run)
    }

    pub fn is_workflow(&self, id: &str) -> Result<bool> {
        Self::workflow_bound(&self.connect()?, id)
    }

    fn workflow_bound(conn: &Connection, id: &str) -> Result<bool> {
        Ok(has_table(conn, "workflow_runs")?
            && conn
                .prepare("SELECT 1 FROM workflow_runs WHERE run_id=?")?
                .exists([id])?)
    }

    fn worker_started(conn: &Connection, id: &str) -> Result<bool> {
        Ok(conn
            .prepare(
                "SELECT 1 FROM attempts a JOIN outbox_actions o USING(run_id,action_id)
             WHERE a.run_id=? AND a.role='worker' AND a.pid IS NOT NULL
             AND a.status IN ('dispatched','exited') AND o.status <> 'failed'",
            )?
            .exists([id])?)
    }

    // Worker edits can change the dirty digest, never the repository or approved commit.
    fn approved_checkout(conn: &Connection, run: &RunRecord, rev: &str) -> Result<bool> {
        let tree = Path::new(&run.worktree_path);
        Ok(
            rev.split_once(':').map(|p| p.0) == run.base_rev.split_once(':').map(|p| p.0)
                && validate_state_dir(tree, &[]).is_ok_and(|path| path == tree)
                && resolve_git_common_root(tree).as_deref() == Some(Path::new(&run.repo_root))
                && (rev == run.base_rev || Self::worker_started(conn, &run.run_id)?),
        )
    }

    pub(crate) fn workflow_baseline_matches(
        &self,
        run: &RunRecord,
        observed: Option<&str>,
    ) -> Result<bool> {
        let conn = self.connect()?;
        if !Self::workflow_bound(&conn, &run.run_id)? {
            return Ok(true);
        }
        if let Some(rev) = observed {
            return Self::approved_checkout(&conn, run, rev);
        }
        let disk = crate::disk_gate::snapshot_worktree(Path::new(&run.worktree_path))?;
        Ok(disk.git_ok && Self::approved_checkout(&conn, run, &disk.rev_id)?)
    }

    fn require_candidate(conn: &Connection, run: &RunRecord, expected: &str) -> Result<()> {
        let disk = crate::disk_gate::snapshot_worktree(Path::new(&run.worktree_path))?;
        ensure!(
            disk.git_ok
                && disk.rev_id == expected
                && (!Self::workflow_bound(conn, &run.run_id)?
                    || Self::approved_checkout(conn, run, &disk.rev_id)?),
            "Worktree, Git root or candidate changed"
        );
        Ok(())
    }

    pub(crate) fn continuing_worker(&self, attempt: &AttemptRecord) -> Result<bool> {
        Ok(attempt.role == "worker"
            && decision_controls::checkpoint(&self.connect()?, attempt)?.is_some())
    }

    fn check_launch_limits(
        conn: &Connection,
        run: &RunRecord,
        spawn: Option<(&crate::resources::Permit, &str)>,
    ) -> Result<()> {
        // Reload after probes and Git observation. A stdin handoff is not another spawn.
        let limits = if spawn.is_some() {
            Self::settings_for(conn, run)?.map(|(host, mut view)| {
                crate::resources::Limits::take(host, &mut view, Path::new(&run.worktree_path))
            })
        } else {
            None
        };
        ensure!(
            launch_allowed(run) && limits::stop(conn, &run.run_id, None)?.is_none(),
            "Run stopped before launch"
        );
        if let Some((permit, role)) = spawn {
            permit.check(limits.as_ref(), role)?;
        }
        Ok(())
    }

    fn authorize_launch(
        conn: &Connection,
        run: &RunRecord,
        attempt: &AttemptRecord,
        spawn: Option<&crate::resources::Permit>,
    ) -> Result<Option<i64>> {
        // Both spawn and the first prompt write are independently authorized.
        if attempt.role == "reviewer" {
            require_sessions(conn, &run.run_id, false)?;
        }
        let checkpoint = decision_controls::checkpoint(conn, attempt)?;
        if Self::workflow_bound(conn, &run.run_id)? || checkpoint.is_some() {
            let act = action(conn, &run.run_id, attempt.action_id)?;
            let rev = act.payload["launchRev"]
                .as_str()
                .context("Missing workflow launch baseline")?;
            ensure!(
                checkpoint.as_ref().is_none_or(|(_, target)| target == rev),
                "Approved worker checkpoint changed before launch"
            );
            Self::require_candidate(conn, run, rev)?;
        }
        Self::check_launch_limits(conn, run, spawn.map(|p| (p, attempt.role.as_str())))?;
        Ok(checkpoint.map(|(id, _)| id))
    }

    // A restored path and reused run ID do not establish ownership of old host slots.
    pub(crate) fn slot_instance(&self, id: &str, create: bool) -> Result<Option<String>> {
        let conn = self.connect()?;
        if has_table(&conn, "slot_instances")? {
            let key = conn
                .query_row(
                    "SELECT nonce FROM slot_instances WHERE run_id=?",
                    [id],
                    |r| r.get(0),
                )
                .optional()?;
            if key.is_some() {
                return Ok(key);
            }
        }
        if !create {
            return Ok(None);
        }
        self.transaction(|conn| {
            conn.execute_batch("CREATE TABLE IF NOT EXISTS slot_instances(
                 run_id TEXT PRIMARY KEY REFERENCES runs(run_id) ON DELETE CASCADE, nonce TEXT NOT NULL)")?;
            conn.execute("INSERT INTO slot_instances(run_id,nonce) VALUES (?,?)
                          ON CONFLICT(run_id) DO NOTHING", (id, uuid::Uuid::new_v4().simple().to_string()))?;
            Ok(Some(conn.query_row("SELECT nonce FROM slot_instances WHERE run_id=?", [id], |r| r.get(0))?))
        })
    }

    pub(crate) fn has_open_sessions(&self, id: &str) -> Result<bool> {
        crate::session_ledger::sessions_block(&self.connect()?, id, true)
    }

    pub fn needs_reconciliation(&self, id: &str) -> Result<bool> {
        Ok(self.connect()?.prepare(
            "SELECT 1 FROM attempts WHERE run_id=? AND status IN ('reserved','starting','sending','dispatched')"
        )?.exists([id])?)
    }

    /// Return (run, created). Compare the approved input and insert its binding under
    /// the same write lock as tasks, so a duplicate request can never renew a budget.
    pub fn admit_run(
        &self,
        run_id: &str,
        repo_root: &Path,
        worktree_path: &Path,
        base_rev: &str,
        tasks: &[TaskSpec],
        budget_max_turns: i64,
        budget_max_usd: f64,
        owner_id: &str,
        settings: Option<(&Path, &Path)>,
        limits: RunLimits,
        workflow: Option<WorkflowApproval<'_>>,
    ) -> Result<(RunRecord, bool)> {
        ensure!(
            !tasks.is_empty(),
            InvariantViolationError("At least one task is required to create a run".into())
        );
        ensure!(
            budget_max_turns >= 0 && budget_max_usd >= 0.0,
            InvariantViolationError("Budget limits must be non-negative".into())
        );
        validate_state_dir(&self.state_dir, &[repo_root, worktree_path])?;
        let repo = resolve(repo_root)?;
        let worktree = resolve(worktree_path)?;
        let roots = settings
            .map(|(g, h)| settings_roots(g, h, &repo, &worktree))
            .transpose()?;
        self.transaction(|conn| {
            let tree = worktree.to_str().context("Invalid worktree path")?;
            if let Some(approval) = &workflow {
                if let Some(hash) = conn.query_row(
                    "SELECT approval_sha256 FROM workflow_runs WHERE run_id=?", [run_id],
                    |r| r.get::<_,String>(0)).optional()? {
                    let existing = run(conn,run_id)?;
                    ensure!(hash == approval.sha256 && existing.worktree_path == tree
                        && Path::new(&existing.repo_root) == repo,
                        "Workflow repository, plan or policy changed; reconcile the original approval first");
                    // A pending writer must still be audited, even if its startup changed disk.
                    ensure!(existing.active_writer_attempt_id.is_some()
                        || (approval.clean_baseline && existing.base_rev == base_rev)
                        || Self::worker_started(conn, run_id)?,
                        "Workflow checkout changed before its first worker");
                    return Ok((existing,false));
                }
                ensure!(!approval.resume_only, "No matching workflow to resume");
                ensure!(approval.clean_baseline, "New workflows require a clean approved checkout");
            }
            // Legacy manual runs can coexist with each other, not with an active workflow.
            if workflow.is_some() || has_table(conn, "workflow_runs")? {
                let other: Option<String> = conn.query_row(
                    "SELECT r.run_id FROM runs r LEFT JOIN workflow_runs w USING(run_id)
                     WHERE r.worktree_path=? AND (? OR w.run_id IS NOT NULL)
                     AND r.status IN ('active','budgetExhausted') LIMIT 1",
                    (tree, workflow.is_some()), |row| row.get(0)).optional()?;
                if let Some(other) = other {
                    anyhow::bail!("Worktree already has an unfinished run: {other}; reconcile it first");
                }
            }
            let created = conn.query_row("INSERT INTO runs
                (run_id,repo_root,worktree_path,base_rev,budget_max_turns,budget_max_usd,status,owner_id,lease_heartbeat_at,created_at,updated_at)
                VALUES (?1,?2,?3,?4,?5,?6,'active',?7,?8,?8,?8) RETURNING *",
                params![run_id, repo.to_str().context("Invalid repo path")?, worktree.to_str().context("Invalid worktree path")?,
                    base_rev, budget_max_turns, budget_max_usd, owner_id, utc_now()], run_row)?;
            limits::persist(conn,&created,limits)?;
            if let Some(approval) = workflow {
                conn.execute("INSERT INTO workflow_runs(run_id,approval_sha256) VALUES (?,?)", (run_id,approval.sha256))?;
            }
            if let Some((global,host)) = roots {
                conn.execute("INSERT INTO run_settings(run_id,global_root,host_root) VALUES (?,?,?)",
                    (run_id,global.to_str().context("Invalid global settings path")?,host.to_str().context("Invalid host settings path")?))?;
            }
            let mut insert = conn.prepare("INSERT INTO tasks
                (run_id,task_id,title,spec,allowed_paths_json,dod_commands_json,depends_on_json,status)
                VALUES (?,?,?,?,?,?,?,'ready')")?;
            for t in tasks {
                let c = crate::verification::Contract::compile(t.verification.clone(), &t.dod_commands)?;
                let commands: Vec<_> = c.checks.iter().map(|check| &check.argv).collect();
                insert.execute(params![run_id, t.task_id, t.title, t.spec, serde_json::to_string(&t.allowed_paths)?,
                    serde_json::to_string(&commands)?, serde_json::to_string(&t.depends_on)?])?;
                evidence::pin(conn, &created, t, &c)?;
            }
            Ok((created,true))
        })
    }

    fn list<T>(
        &self,
        sql: &str,
        params: impl Params,
        map: fn(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>> {
        let conn = self.connect()?;
        let mut statement = conn.prepare(sql)?;
        let rows = statement.query_map(params, map)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn get_run(&self, run_id: &str) -> Result<RunRecord> {
        run(&self.connect()?, run_id)
    }
    pub fn get_task(&self, run_id: &str, task_id: i64) -> Result<TaskRecord> {
        task(&self.connect()?, run_id, task_id)
    }
    pub fn list_runs(&self) -> Result<Vec<RunRecord>> {
        self.list("SELECT * FROM runs ORDER BY created_at DESC", [], run_row)
    }
    pub fn list_tasks(&self, run_id: &str) -> Result<Vec<TaskRecord>> {
        self.list(
            "SELECT * FROM tasks WHERE run_id=? ORDER BY task_id",
            [run_id],
            task_row,
        )
    }
    pub fn list_outbox(&self, run_id: &str) -> Result<Vec<OutboxRecord>> {
        self.list(
            "SELECT * FROM outbox_actions WHERE run_id=? ORDER BY action_id",
            [run_id],
            outbox_row,
        )
    }
    pub fn list_attempts(&self, run_id: &str) -> Result<Vec<AttemptRecord>> {
        self.list(
            "SELECT * FROM attempts WHERE run_id=? ORDER BY attempt_id",
            [run_id],
            attempt_row,
        )
    }
    pub fn list_decisions(&self, run_id: &str, open_only: bool) -> Result<Vec<DecisionRecord>> {
        self.list("SELECT * FROM decisions WHERE run_id=? AND (NOT ? OR status='open') ORDER BY decision_id",
            (run_id, open_only), decision_row)
    }
    pub fn read_raw_trace_events(&self, run_id: &str) -> Result<Vec<Value>> {
        self.list(
            "SELECT event_json FROM trace_events WHERE run_id=? ORDER BY seq",
            [run_id],
            |r| json_column(r, "event_json"),
        )
    }

    pub fn restart_manager(&self, run_id: &str, new_owner_id: &str) -> Result<RunRecord> {
        self.restart_with_policy(run_id, new_owner_id, None)
    }

    pub(crate) fn restart_with_policy(
        &self,
        run_id: &str,
        new_owner_id: &str,
        policy: Option<&crate::adapters::RuntimePolicy>,
    ) -> Result<RunRecord> {
        let (current, deliveries) = self.mutate(run_id, None, |conn, _| {
            let updated = conn.query_row("UPDATE runs SET owner_epoch=owner_epoch+1,owner_id=?1,lease_heartbeat_at=?2,updated_at=?2
                WHERE run_id=?3 RETURNING *", (new_owner_id, utc_now(), run_id), run_row)?;
            trace(conn, &updated, "manager", "managerRestart", json!({}))?;
            let (current,mut deliveries)=Self::stop_reservations(conn, updated, "Manager changed before launch")?;
            if launch_allowed(&current) {
                decision_controls::hold_legacy_rate_stops(conn,&current,policy,&mut deliveries)?;
            }
            Ok((current,deliveries))
        })?;
        self.ack_interruptions(current, deliveries)
    }

    // One read-only connection observes other writers. No decision, timer or hold is
    // consumed here: selection rechecks all predicates under the normal epoch fence.
    pub(crate) fn rest(
        &self,
        id: &str,
        epoch: i64,
        pending: usize,
        waits: &[Value],
        until: chrono::DateTime<chrono::Utc>,
    ) -> Result<Wake> {
        let conn = self.connect()?;
        let version = || conn.query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0));
        let before = version()?;
        let current = run(&conn, id)?;
        if current.owner_epoch != epoch || !launch_allowed(&current) {
            return Ok(Wake::Changed);
        }
        if let Some(reason) =
            worktree_conflict(&self.state_dir, &conn, &current, ActionKind::WorkerTurn, 0)?
        {
            return Ok(Wake::Held(reason));
        }
        // Register first, then check for releases between selection and registration.
        if self.list_decisions(id, true)?.len() != pending || self.waits(id)? != waits {
            return Ok(Wake::Changed);
        }
        let beat = std::time::Instant::now();
        while let Ok(left) = (until - chrono::Utc::now()).to_std() {
            if version()? != before {
                return Ok(Wake::Changed);
            }
            if left.is_zero() || beat.elapsed() >= Duration::from_secs(5) {
                break;
            }
            std::thread::sleep(left.min(Duration::from_millis(250)));
        }
        Ok(Wake::Timer)
    }

    pub fn heartbeat(&self, run_id: &str, epoch: i64) -> Result<()> {
        self.mutate(run_id, Some(epoch), |conn, _| {
            conn.execute(
                "UPDATE runs SET lease_heartbeat_at=?1,updated_at=?1 WHERE run_id=?2",
                (utc_now(), run_id),
            )?;
            Ok(())
        })
    }

    pub fn schedule_action(
        &self,
        run_id: &str,
        epoch: i64,
        task_id: i64,
        kind: ActionKind,
        action_id: Option<i64>,
        payload: Option<Value>,
    ) -> Result<Option<OutboxRecord>> {
        self.mutate(run_id, Some(epoch), |conn, mut run| {
            enqueue(conn, &mut run, task_id, kind, action_id, payload, true)
        })
    }

    pub(crate) fn launch_dod(
        &self,
        id: &str,
        epoch: i64,
        tid: i64,
        rev: &str,
        permit: &mut crate::resources::Permit,
        cmd: &mut std::process::Command,
    ) -> Result<std::io::Result<std::process::Child>> {
        self.mutate(id, Some(epoch), |conn, run| {
            ensure!(
                launch_allowed(&run) && limits::stop(conn, &run.run_id, None)?.is_none(),
                "Run stopped before DoD"
            );
            let current = task(conn, id, tid)?;
            ensure!(
                current.status == TaskStatus::Ready
                    && current.pre_block_status.as_deref() == Some("verification")
                    && current.reported_rev.as_deref() == Some(rev),
                "Reported candidate changed before DoD"
            );
            ensure!(
                worktree_conflict(&self.state_dir, conn, &run, ActionKind::WorkerTurn, tid)?
                    .is_none(),
                "Worktree occupied before DoD"
            );
            Self::require_candidate(conn, &run, rev).context("Worktree changed before DoD")?;
            // Commit-independent: even a rollback or dead manager cannot free a live child.
            permit.protect_verification(verification_marker(&self.state_dir, &run))?;
            Self::check_launch_limits(conn, &run, Some((permit, "dod")))?;
            let child = cmd.spawn();
            if child.is_ok() {
                permit.started();
            }
            Ok(child)
        })
    }

    pub(crate) fn worktree_busy(
        &self,
        run: &RunRecord,
        kind: ActionKind,
        tid: i64,
    ) -> Result<bool> {
        Ok(worktree_conflict(&self.state_dir, &self.connect()?, run, kind, tid)?.is_some())
    }

    pub fn dispatch_action(
        &self,
        run_id: &str,
        epoch: i64,
        action_id: i64,
        role: &str,
        harness: &str,
        model: &str,
        effort: &str,
        report_path: Option<&str>,
    ) -> Result<(OutboxRecord, AttemptRecord)> {
        self.begin_attempt(
            run_id,
            epoch,
            action_id,
            role,
            harness,
            model,
            effort,
            report_path,
            "dispatched",
            || Ok(()),
        )
        .map(|(records, ())| records)
    }

    pub(crate) fn reserve_action<T>(
        &self,
        run_id: &str,
        epoch: i64,
        action_id: i64,
        role: &str,
        binding: &crate::adapters::RoleBinding,
        report_path: Option<&str>,
        observe: impl FnOnce() -> Result<T>,
    ) -> Result<((OutboxRecord, AttemptRecord), T)> {
        self.begin_attempt(
            run_id,
            epoch,
            action_id,
            role,
            &binding.harness,
            &binding.model,
            &binding.effort,
            report_path,
            "reserved",
            observe,
        )
    }

    fn begin_attempt<T>(
        &self,
        run_id: &str,
        epoch: i64,
        action_id: i64,
        role: &str,
        harness: &str,
        model: &str,
        effort: &str,
        report_path: Option<&str>,
        status: &str,
        observe: impl FnOnce() -> Result<T>,
    ) -> Result<((OutboxRecord, AttemptRecord), T)> {
        self.mutate(run_id, Some(epoch), |conn, run| {
            ensure!(matches!(run.status, RunStatus::Active | RunStatus::BudgetExhausted),
                InvariantViolationError(format!("Cannot dispatch in run status {}", run.status)));
            let mut act = action(conn, run_id, action_id)?;
            ensure!(act.status == OutboxStatus::Prepared, InvariantViolationError(format!(
                "Action {action_id} is {}, not prepared (blind re-dispatch forbidden)", act.status)));
            validate_payload(&act.payload)?;
            let tid = act.task_id;
            let expected = match act.kind {
                ActionKind::WorkerTurn => "worker",
                ActionKind::ReviewerTurn => "reviewer",
                ActionKind::CoordinatorTurn => "coordinator",
            };
            ensure!(role == expected, InvariantViolationError(format!("{} requires role {expected}", act.kind)));
            ensure!(launch_allowed(&run) && limits::stop(conn,run_id,Some((tid,role)))?.is_none(), "Run stopped before dispatch");
            ensure!(!waits::waiting(conn,run_id,tid)?,"Task is awaiting an event");
            if act.kind != ActionKind::CoordinatorTurn {
                if let Some(reason) = worktree_conflict(&self.state_dir,conn, &run, act.kind, tid)? {
                    return Err(InvariantViolationError(reason).into());
                }
            }
            let attempt_id: i64 = conn.query_row("SELECT COALESCE(MAX(attempt_id),0)+1 FROM attempts WHERE run_id=?", [run_id], |r| r.get(0))?;
            let now = utc_now();
            match act.kind {
                ActionKind::WorkerTurn => {
                    ensure!(conn.execute("UPDATE tasks SET status='running' WHERE run_id=? AND task_id=? AND status='ready' AND pre_block_status IS NOT 'verification'", (run_id,tid))? == 1,
                        InvariantViolationError(format!("Task {tid} is not ready for worker dispatch")));
                    conn.execute("UPDATE runs SET active_writer_attempt_id=?,active_writer_task_id=?,updated_at=? WHERE run_id=?",
                        (attempt_id, tid, &now, run_id))?;
                }
                ActionKind::ReviewerTurn => {
                    let status: TaskStatus = conn.query_row("SELECT status FROM tasks WHERE run_id=? AND task_id=?", (run_id,tid), |r| r.get(0))?;
                    ensure!(status == TaskStatus::Verified, InvariantViolationError(format!("Task {tid} must be verified before reviewer dispatch (got {status})")));
                    require_sessions(conn, run_id, false)?;
                    evidence::require_review(conn, &run, tid)?;
                }
                ActionKind::CoordinatorTurn => {}
            }
            let attempt = conn.query_row("INSERT INTO attempts
                (run_id,attempt_id,task_id,action_id,role,harness,model,effort,status,report_path,started_at)
                VALUES (?,?,?,?,?,?,?,?,?,?,?) RETURNING *",
                params![run_id,attempt_id,tid,action_id,role,harness,model,effort,status,report_path,now], attempt_row)?;
            act.status = OutboxStatus::DispatchedUnknown;
            act.attempt_id = Some(attempt_id);
            act.updated_at = now;
            conn.execute("UPDATE outbox_actions SET status=?,attempt_id=?,updated_at=? WHERE run_id=? AND action_id=?",
                (act.status,attempt_id,&act.updated_at,run_id,action_id))?;
            trace(conn, &run, "manager", "dispatchAction", json!({"epoch":epoch,"actionId":action_id,"attempt":attempt_id}))?;
            // A definitive resource denial rolls back the reservation, not the paid preparation.
            Ok(((act, attempt), observe()?))
        })
    }

    pub(crate) fn record_launch_baseline(
        &self,
        attempt: &AttemptRecord,
        epoch: i64,
        rev: &str,
        plan: &crate::strategy::TurnPlan,
    ) -> Result<()> {
        self.mutate(&attempt.run_id, Some(epoch), |conn, _| {
            let updated = conn.execute("UPDATE outbox_actions SET payload_json=json_set(payload_json,'$.launchRev',?1)
                WHERE run_id=?2 AND attempt_id=?3 AND status='dispatchedUnknown'
                AND EXISTS (SELECT 1 FROM attempts WHERE run_id=?2 AND attempt_id=?3 AND status='reserved')",
                (rev,&attempt.run_id,attempt.attempt_id))?;
            anyhow::ensure!(updated == 1, "expected one reserved dispatch");
            // Legacy action payloads can contain caller-provided fields. Keep receipts separate.
            conn.execute_batch("CREATE TABLE IF NOT EXISTS turn_plans(
                run_id TEXT NOT NULL, attempt_id INTEGER NOT NULL, plan TEXT NOT NULL,
                PRIMARY KEY(run_id,attempt_id),
                FOREIGN KEY(run_id,attempt_id) REFERENCES attempts(run_id,attempt_id))")?;
            conn.execute("INSERT INTO turn_plans VALUES (?,?,?)",
                (&attempt.run_id,attempt.attempt_id,serde_json::to_string(plan)?))?;
            Ok(())
        })
    }

    // Commit uncertainty before any external effect. A crash during spawn or
    // PID persistence must never roll back to a releasable reservation.
    pub(crate) fn launch<T>(
        &self,
        attempt: &AttemptRecord,
        epoch: i64,
        permit: &crate::resources::Permit,
        spawn: impl FnOnce() -> Result<(T, Option<u32>, Option<String>)>,
    ) -> Result<T> {
        self.mutate(&attempt.run_id, Some(epoch), |conn, run| {
            ensure!(
                launch_allowed(&run) && limits::stop(conn, &run.run_id, None)?.is_none(),
                "Run stopped before launch"
            );
            ensure!(
                conn.execute(
                    "UPDATE attempts SET status='dispatched'
                WHERE run_id=? AND attempt_id=? AND status='reserved' AND pid IS NULL",
                    (&run.run_id, attempt.attempt_id)
                )? == 1,
                "Attempt is not reserved"
            );
            Ok(())
        })?;
        self.mutate(&attempt.run_id, Some(epoch), |conn, run| {
            let result =
                Self::authorize_launch(conn, &run, attempt, Some(permit)).and_then(|_| spawn());
            let (child, pid, marker) = match result {
                Ok(value) => value,
                Err(err) => {
                    // Only a definitive spawn failure may undo the intent.
                    conn.execute("UPDATE attempts SET status='reserved' WHERE run_id=? AND attempt_id=?",
                        (&run.run_id, attempt.attempt_id))?;
                    return Ok(Err(err));
                }
            };
            if let Some(pid) = pid {
                conn.execute("UPDATE attempts SET status='starting',pid=?,pid_start_time=? WHERE run_id=? AND attempt_id=?",
                    (pid,marker,&run.run_id,attempt.attempt_id))?;
            }
            Ok(Ok(child))
        })?
    }

    pub(crate) fn authorize_prompt(
        &self,
        attempt: &AttemptRecord,
        epoch: i64,
        pid: u32,
        marker: Option<&str>,
    ) -> Result<()> {
        self.mutate(&attempt.run_id, Some(epoch), |conn, run| {
            ensure!(launch_allowed(&run) && limits::stop(conn,&run.run_id,None)?.is_none(), "Run stopped before stdin");
            ensure!(conn.execute("UPDATE attempts SET pid=?1,pid_start_time=?2
                WHERE run_id=?3 AND attempt_id=?4 AND ((status='starting' AND pid=?1 AND pid_start_time IS ?2)
                OR (status='dispatched' AND pid IS NULL))",
                (pid, marker, &run.run_id, attempt.attempt_id))? == 1, "Unconfirmed process at stdin handoff");
            Ok(())
        })
    }

    pub(crate) fn handoff(
        &self,
        attempt: &AttemptRecord,
        epoch: i64,
        pid: u32,
        first_write: impl FnOnce() -> Result<usize>,
    ) -> Result<usize> {
        self.mutate(&attempt.run_id, Some(epoch), |conn, run| {
            ensure!(
                launch_allowed(&run) && limits::stop(conn, &run.run_id, None)?.is_none(),
                "Run stopped before stdin handoff"
            );
            ensure!(
                conn.execute(
                    "UPDATE attempts SET status='sending'
                WHERE run_id=? AND attempt_id=? AND status='starting' AND pid=?",
                    (&run.run_id, attempt.attempt_id, pid)
                )? == 1,
                "Stale stdin handoff"
            );
            Ok(())
        })?;
        // Only commit dispatched with a positive write. Losing the lease or
        // rolling back this transaction leaves an auditable, uncertain intent.
        self.mutate(&attempt.run_id, Some(epoch), |conn, run| {
            ensure!(
                conn.execute(
                    "UPDATE attempts SET status='dispatched'
                 WHERE run_id=? AND attempt_id=? AND status='sending' AND pid=?",
                    (&run.run_id, attempt.attempt_id, pid)
                )? == 1,
                "Stale stdin intent"
            );
            let mut checkpoint = None;
            let written = Self::authorize_launch(conn, &run, attempt, None).and_then(|id| {
                checkpoint = id;
                let n = first_write()?;
                ensure!(n > 0, "No prompt bytes written");
                Ok(n)
            });
            if let (Ok(_), Some(id)) = (&written, checkpoint) {
                // A failed commit leaves 'sending' and must be reconciled, never resent.
                ensure!(conn.execute("UPDATE decision_controls SET effect='resumed' WHERE decision_id=? AND effect='resume_worker'", [id])? == 1,
                    "Lost worker continuation approval");
            }
            if written.is_err() {
                conn.execute(
                    "UPDATE attempts SET status='starting' WHERE run_id=? AND attempt_id=?",
                    (&run.run_id, attempt.attempt_id),
                )?;
            }
            Ok(written)
        })?
    }

    fn stop_reservations(
        conn: &Connection,
        mut current: RunRecord,
        reason: &str,
    ) -> Result<(RunRecord, Vec<i64>)> {
        let mut stmt =
            conn.prepare("SELECT * FROM attempts WHERE run_id=? AND status='reserved'")?;
        let pending = stmt
            .query_map([&current.run_id], attempt_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut deliveries = Vec::with_capacity(pending.len());
        for attempt in pending {
            deliveries.push(Self::settle_interruption(
                conn,
                &current,
                &attempt,
                "launch_interrupted",
                reason,
            )?);
            current = run(conn, &current.run_id)?;
        }
        Ok((current, deliveries))
    }

    fn ack_interruptions(&self, current: RunRecord, deliveries: Vec<i64>) -> Result<RunRecord> {
        for id in deliveries {
            self.mark_delivery_acked(&current.run_id, current.owner_epoch, id)?;
        }
        Ok(current)
    }

    pub(crate) fn abort_launch(
        &self,
        attempt: &AttemptRecord,
        epoch: i64,
        permission: &str,
        reason: &str,
    ) -> Result<bool> {
        // Startup itself can write. Observe only after confirmed exit and while
        // the durable worktree reservation is still held, outside the SQL lock.
        let pending = self
            .connect()?
            .query_row(
                "SELECT * FROM attempts WHERE run_id=? AND attempt_id=? AND status IN ('starting','sending')",
                (&attempt.run_id, attempt.attempt_id),
                attempt_row,
            )
            .optional()?;
        let observed = if let Some(started) = pending {
            ensure!(
                crate::process_fence::verify_process_exited(
                    started.pid,
                    started.pid_start_time.as_deref()
                )
                .confirmed_exited,
                "Cannot audit a live startup process"
            );
            let root = self.get_run(&attempt.run_id)?.worktree_path;
            Some(crate::disk_gate::snapshot_worktree(Path::new(&root)))
        } else {
            None
        };
        let (settled, delivery) = self.mutate(&attempt.run_id, Some(epoch), |conn, run| {
            let stored = conn.query_row(
                "SELECT * FROM attempts WHERE run_id=? AND attempt_id=?",
                (&attempt.run_id, attempt.attempt_id),
                attempt_row,
            )?;
            if stored.status == "dispatched" {
                return Ok((false, None));
            }
            if stored.status == "exited" {
                return Ok((true, None));
            }
            let mut violation = None;
            if matches!(stored.status.as_str(), "starting" | "sending") {
                let after = observed.context("Missing post-startup observation")?;
                let action = action(conn, &run.run_id, stored.action_id)?;
                let expected = action.payload.get("launchRev").and_then(Value::as_str);
                // Without a durable write receipt neither role can justify an edit.
                let actual = after
                    .as_ref()
                    .ok()
                    .filter(|s| s.git_ok)
                    .map(|s| s.rev_id.as_str());
                if actual.is_none() || actual != expected {
                    let rev = actual.unwrap_or("unverified");
                    trace(
                        conn,
                        &run,
                        &stored.role,
                        "writeAttempt",
                        json!({"taskId":stored.task_id,"inAllowedPaths":false,"rev":rev}),
                    )?;
                    let denied = if stored.role == "reviewer" {
                        "read_only_violation"
                    } else {
                        "write_outside_allowed_paths"
                    };
                    violation = Some((
                        denied,
                        format!(
                            "Unauthorized or unverifiable edits before confirmed stdin ({} -> {rev})",
                            expected.unwrap_or("unknown")
                        ),
                    ));
                }
            }
            let (permission, reason) = violation
                .as_ref()
                .map(|(p, r)| (*p, r.as_str()))
                .unwrap_or((permission, reason));
            Ok((
                true,
                Some(Self::settle_interruption(
                    conn, &run, &stored, permission, reason,
                )?),
            ))
        })?;
        if let Some(id) = delivery {
            self.mark_delivery_acked(&attempt.run_id, epoch, id)?;
        }
        Ok(settled)
    }

    fn settle_interruption(
        conn: &Connection,
        run: &RunRecord,
        attempt: &AttemptRecord,
        permission: &str,
        reason: &str,
    ) -> Result<i64> {
        ensure!(
            (attempt.status == "reserved" && attempt.pid.is_none())
                || (matches!(attempt.status.as_str(), "starting" | "sending")
                    && crate::process_fence::verify_process_exited(
                        attempt.pid,
                        attempt.pid_start_time.as_deref()
                    )
                    .confirmed_exited),
            "Cannot settle a live or dispatched attempt"
        );
        let id = &run.run_id;
        let action_id = attempt.action_id;
        let uncertain = attempt.status == "sending";
        let status = if uncertain {
            OutboxStatus::ReconcileHold
        } else {
            OutboxStatus::Failed
        };
        ensure!(conn.execute("UPDATE outbox_actions SET status=?,updated_at=? WHERE run_id=? AND action_id=? AND status='dispatchedUnknown'",
            (status,utc_now(),id,action_id))? == 1, "Cannot settle an already reconciled launch");
        trace(
            conn,
            run,
            "manager",
            "reconcileAction",
            json!({"epoch":run.owner_epoch,"actionId":action_id,"outcome":(!uncertain).then_some(false),"costExhausted":false}),
        )?;
        let (did, _) = Self::receive_new(
            conn,
            run.clone(),
            attempt.task_id,
            DeliveryOutcome::PermissionDenied,
            DeliveryOptions {
                attempt_id: Some(attempt.attempt_id),
                role: &attempt.role,
                permission_request: Some(
                    json!({"requested_permission":permission,"target":run.worktree_path,"reason":reason}),
                ),
                ..Default::default()
            },
        )?;
        Ok(did)
    }

    pub fn record_attempt_process(
        &self,
        run_id: &str,
        epoch: i64,
        attempt_id: i64,
        pid: Option<u32>,
        pid_start_time: Option<&str>,
        session_id: Option<&str>,
    ) -> Result<()> {
        self.mutate(run_id, Some(epoch), |conn, _| {
            Self::process_receipt(conn, run_id, attempt_id, pid, pid_start_time, session_id)
        })
    }

    fn process_receipt(
        conn: &Connection,
        run_id: &str,
        attempt_id: i64,
        pid: Option<u32>,
        pid_start_time: Option<&str>,
        session_id: Option<&str>,
    ) -> Result<()> {
        // The completed turn may fill in session data but cannot replace the spawned PID.
        ensure!(conn.execute("UPDATE attempts SET pid=COALESCE(?1,pid),pid_start_time=COALESCE(?2,pid_start_time),session_id=COALESCE(?3,session_id)
                WHERE run_id=?4 AND attempt_id=?5 AND (pid IS NULL OR ?1 IS NULL OR pid=?1)
                AND (pid_start_time IS NULL OR ?2 IS NULL OR pid_start_time=?2)",
                (pid,pid_start_time,session_id,run_id,attempt_id))? == 1,
                InvariantViolationError(format!("Process identity mismatch for attempt {attempt_id}")));
        if let Some(session) = session_id {
            conn.execute("UPDATE outbox_actions SET external_session_id=?,updated_at=? WHERE run_id=? AND attempt_id=?",
                    (session,utc_now(),run_id,attempt_id))?;
        }
        Ok(())
    }

    pub(crate) fn rate_reset(&self, attempt: &AttemptRecord) -> Result<Option<String>> {
        rate_reset(&self.connect()?, &attempt.run_id, attempt.action_id)
    }

    pub(crate) fn confirmed(&self, attempt: &AttemptRecord) -> Result<bool> {
        Ok(
            action(&self.connect()?, &attempt.run_id, attempt.action_id)?.status
                == OutboxStatus::Confirmed,
        )
    }

    pub fn reconcile_action(
        &self,
        run_id: &str,
        epoch: i64,
        action_id: i64,
        outcome: Option<bool>,
        cost_delta_usd: f64,
    ) -> Result<OutboxRecord> {
        self.settle(run_id, epoch, action_id, outcome, cost_delta_usd, None)
    }

    pub(crate) fn settle(
        &self,
        run_id: &str,
        epoch: i64,
        action_id: i64,
        outcome: Option<bool>,
        cost_delta_usd: f64,
        result: Option<&crate::adapters::TurnResult>,
    ) -> Result<OutboxRecord> {
        let (act, receipt) = self.mutate(run_id, Some(epoch), |conn, mut run| {
            let mut act = action(conn, run_id, action_id)?;
            ensure!(act.status == OutboxStatus::DispatchedUnknown, InvariantViolationError(format!("Cannot reconcile action {action_id} in state {}",act.status)));
            act.status = match outcome {
                Some(true) => OutboxStatus::Confirmed,
                Some(false) => OutboxStatus::Failed,
                None => OutboxStatus::ReconcileHold,
            };
            act.updated_at = utc_now();
            if let Some(result) = result {
                let aid = act.attempt_id.context("Turn result without dispatched attempt")?;
                // A returned session must never become durable ahead of its usage and stop reason.
                if result.pid.is_some() || result.session_id.is_some() {
                    Self::process_receipt(conn,run_id,aid,result.pid,result.pid_start_time.as_deref(),result.session_id.as_deref())?;
                    if result.session_id.is_some() { act.external_session_id.clone_from(&result.session_id); }
                }
                let pending = match result.status.as_str() {
                    "rate_limit" => Some("rate_limit"),
                    "completed" if act.kind == ActionKind::WorkerTurn => Some("pending_report"),
                    status @ ("ambiguous" | "context_gap" | "failed" | "permission_denied" | "session_conflict" | "worker_timeout")
                        if act.kind == ActionKind::WorkerTurn => Some(status),
                    _ => None,
                };
                if let Some(stop) = pending {
                    ensure!(conn.execute("UPDATE attempts SET outcome=?,exit_code=? WHERE run_id=? AND attempt_id=? AND status='dispatched'",
                        (stop, result.exit_code, run_id, aid))? == 1,"Missing dispatched attempt at settlement");
                }
                // Legacy scheduling payloads were caller-defined. Never treat them as receipts.
                conn.execute_batch("CREATE TABLE IF NOT EXISTS turn_receipts(
                    run_id TEXT NOT NULL, action_id INTEGER NOT NULL, usage TEXT NOT NULL, findings TEXT,
                    PRIMARY KEY(run_id,action_id), FOREIGN KEY(run_id,action_id) REFERENCES outbox_actions(run_id,action_id))")?;
                let mut usage = json!({"input_tokens":result.input_tokens,
                    "output_tokens":result.output_tokens, "cost_usd":result.observed_cost_usd});
                if let Some(complete) = result.cost_complete {
                    usage["cost_complete"] = json!(complete);
                }
                if pending == Some("rate_limit") {
                    usage["rate_reset_at"] = json!(result.rate_limit_reset);
                }
                if let Some(execution) = &result.execution {
                    usage["execution_v1"] = json!(execution);
                }
                let mut findings = None;
                if !result.findings.is_empty() && act.kind == ActionKind::ReviewerTurn {
                    let t = task(conn, run_id, act.task_id)?;
                    let scoped: Vec<_> = result.findings.iter().filter(|f| f.in_scope(&t)).take(12).collect();
                    findings = Some(serde_json::to_string(&scoped)?);
                }
                conn.execute("INSERT INTO turn_receipts(run_id,action_id,usage,findings) VALUES (?,?,?,?)",
                    (run_id,action_id,usage.to_string(),findings))?;
            }
            conn.execute("UPDATE outbox_actions SET status=?,updated_at=? WHERE run_id=? AND action_id=?",
                (act.status,&act.updated_at,run_id,action_id))?;
            let mut cost_exhausted = false;
            if cost_delta_usd > 0.0 {
                run.cost_usd += cost_delta_usd;
                cost_exhausted = run.budget_max_usd > 0.0 && run.cost_usd >= run.budget_max_usd && run.status == RunStatus::Active;
                if cost_exhausted { run.status = RunStatus::BudgetExhausted; }
                conn.execute("UPDATE runs SET cost_usd=?,status=?,updated_at=? WHERE run_id=?", (run.cost_usd,run.status,&act.updated_at,run_id))?;
            }
            trace(conn, &run, "manager", "reconcileAction", json!({"epoch":epoch,"actionId":action_id,"outcome":outcome,"costExhausted":cost_exhausted}))?;
            // A timeout cannot become a confirmed dispatch without its decision hold.
            let mut receipt = None;
            if let Some(stop) = result.filter(|r| r.status == "worker_timeout") {
                ensure!(act.kind == ActionKind::WorkerTurn && outcome == Some(true)
                    && stop.exit_code.is_some() && stop.pid_start_time.is_some()
                    && crate::process_fence::verify_process_exited(stop.pid, stop.pid_start_time.as_deref()).confirmed_exited,
                    "Unconfirmed worker timeout");
                let req = stop.permission_request.as_ref().context("Missing timeout decision")?;
                ensure!(req["requested_permission"] == "worker_timeout", "Invalid timeout decision");
                Self::require_candidate(conn, &run, req["target"].as_str().context("Missing checkpoint")?)?;
                let (did, _) = Self::receive_new(conn, run, act.task_id, DeliveryOutcome::PermissionDenied, DeliveryOptions {
                    attempt_id: act.attempt_id, exit_code: stop.exit_code,
                    permission_request: Some(req.clone()), ..Default::default()
                })?;
                receipt = Some(did);
            }
            Ok((act, receipt))
        })?;
        if let Some(did) = receipt {
            self.mark_delivery_acked(run_id, epoch, did)?;
        }
        Ok(act)
    }

    pub fn receive_delivery_and_schedule(
        &self,
        run_id: &str,
        epoch: i64,
        delivery_id: i64,
        task_id: i64,
        outcome: DeliveryOutcome,
        options: DeliveryOptions<'_>,
    ) -> Result<(bool, Option<OutboxRecord>)> {
        self.mutate(run_id, Some(epoch), |conn, run| {
            if outcome == DeliveryOutcome::DiskVerified {
                ensure!(
                    conn.prepare(
                        "SELECT 1 FROM processed_deliveries WHERE run_id=? AND delivery_id=?"
                    )?
                    .exists((run_id, delivery_id))?,
                    InvariantViolationError(
                        "Disk verification requires manager observations".into()
                    )
                );
                return Ok((false, None));
            }
            Self::receive(conn, run, delivery_id, task_id, outcome, options)
        })
    }

    pub(crate) fn deliver(
        &self,
        run_id: &str,
        epoch: i64,
        task_id: i64,
        outcome: DeliveryOutcome,
        options: DeliveryOptions<'_>,
    ) -> Result<Option<OutboxRecord>> {
        let (id, next) = self.mutate(run_id, Some(epoch), |conn, run| {
            Self::receive_new(conn, run, task_id, outcome, options)
        })?;
        self.mark_delivery_acked(run_id, epoch, id)?;
        Ok(next)
    }

    // Allocate under the same write lock as receive: a concurrent approval can
    // also create a delivery. Only externally supplied IDs may be redeliveries.
    fn receive_new(
        conn: &Connection,
        run: RunRecord,
        task_id: i64,
        outcome: DeliveryOutcome,
        options: DeliveryOptions<'_>,
    ) -> Result<(i64, Option<OutboxRecord>)> {
        let id = conn.query_row(
            "SELECT COALESCE(MAX(delivery_id),0)+1 FROM processed_deliveries WHERE run_id=?",
            [&run.run_id],
            |r| r.get(0),
        )?;
        let (accepted, next) = Self::receive(conn, run, id, task_id, outcome, options)?;
        ensure!(
            accepted,
            InvariantViolationError(format!("Duplicate manager delivery {id}"))
        );
        Ok((id, next))
    }

    fn receive(
        conn: &Connection,
        mut run: RunRecord,
        delivery_id: i64,
        task_id: i64,
        outcome: DeliveryOutcome,
        options: DeliveryOptions<'_>,
    ) -> Result<(bool, Option<OutboxRecord>)> {
        let run_id = &run.run_id;
        let epoch = run.owner_epoch;
        let now = utc_now();
        if conn.execute(
            "INSERT INTO processed_deliveries (run_id,delivery_id,received_at) VALUES (?,?,?)
                ON CONFLICT(run_id,delivery_id) DO NOTHING",
            (run_id, delivery_id, &now),
        )? == 0
        {
            return Ok((false, None));
        }
        ensure!(
            conn.prepare("SELECT 1 FROM tasks WHERE run_id=? AND task_id=?")?
                .exists((run_id, task_id))?,
            InvariantViolationError(format!("Unknown task {task_id} in run {run_id}"))
        );
        if matches!(
            outcome,
            DeliveryOutcome::DiskVerified | DeliveryOutcome::ReviewerPass
        ) && Self::workflow_bound(conn, run_id)?
        {
            Self::require_candidate(
                conn,
                &run,
                options.rev.context("Missing workflow candidate")?,
            )?;
        }
        let mut fields =
            json!({"epoch":epoch,"deliveryId":delivery_id,"taskId":task_id,"payload":outcome});
        apply_delivery(conn, &run, task_id, outcome, &options, &now, &mut fields)?;
        let scheduled = match options.next_action {
            Some((aid, kind, payload)) => {
                enqueue(conn, &mut run, task_id, kind, aid, payload, false)?
            }
            None => None,
        };
        if let Some(act) = &scheduled {
            fields["nextActionId"] = act.action_id.into();
            fields["nextKind"] = act.kind.as_str().into();
        }
        trace(conn, &run, "manager", "receiveDelivery", fields)?;
        Ok((true, scheduled))
    }

    pub fn mark_delivery_acked(&self, run_id: &str, epoch: i64, delivery_id: i64) -> Result<()> {
        self.mutate(run_id, Some(epoch), |conn, run| {
            let acked: bool = conn.query_row("SELECT acked FROM processed_deliveries WHERE run_id=? AND delivery_id=?", (run_id,delivery_id), |r| r.get(0))
                .optional()?.ok_or_else(|| InvariantViolationError(format!("Cannot ACK delivery {delivery_id} before it is persisted")))?;
            if !acked {
                conn.execute("UPDATE processed_deliveries SET acked=1,acked_at=? WHERE run_id=? AND delivery_id=?", (utc_now(),run_id,delivery_id))?;
                trace(conn, &run, "manager", "sendAck", json!({"epoch":epoch,"deliveryId":delivery_id}))?;
            }
            Ok(())
        })
    }

    pub(crate) fn receive_worker_exit(
        &self,
        run_id: &str,
        epoch: i64,
        task_id: i64,
        options: DeliveryOptions<'_>,
        failure: Option<&str>,
    ) -> Result<Option<(i64, bool)>> {
        // No recovery step is guaranteed after the last budgeted turn. Commit any
        // observed disk failure and its escalation before acknowledging the worker.
        let (delivery, receipt) = self.mutate(run_id, Some(epoch), |conn, run| {
            let (delivery, _) = Self::receive_new(
                conn,
                run.clone(),
                task_id,
                DeliveryOutcome::WorkerExited,
                options,
            )?;
            let receipt = failure
                .map(|sig| {
                    Self::check_failure(conn, &run, task_id, sig, FailureClass::from_signature(sig))
                })
                .transpose()?;
            Ok((delivery, receipt))
        })?;
        self.mark_delivery_acked(run_id, epoch, delivery)?;
        Ok(receipt)
    }

    pub fn record_check_failure(
        &self,
        run_id: &str,
        epoch: i64,
        task_id: i64,
        failure_sig: &str,
    ) -> Result<(i64, bool)> {
        self.record_classified_failure(
            run_id,
            epoch,
            task_id,
            failure_sig,
            FailureClass::from_signature(failure_sig),
            None,
        )
    }

    pub(crate) fn record_classified_failure(
        &self,
        run_id: &str,
        epoch: i64,
        task_id: i64,
        failure_sig: &str,
        class: FailureClass,
        failed: Option<&crate::disk_gate::CommandRunResult>,
    ) -> Result<(i64, bool)> {
        self.mutate(run_id, Some(epoch), |conn, run| {
            let result = Self::check_failure(conn, &run, task_id, failure_sig, class)?;
            if let Some(command) = failed {
                retry::save_location(conn, &run, &task(conn, run_id, task_id)?, command)?;
            }
            Ok(result)
        })
    }

    pub(crate) fn hold_criteria(
        &self,
        t: &TaskRecord,
        epoch: i64,
        revision: &str,
        sig: &str,
        class: FailureClass,
    ) -> Result<()> {
        let id = &t.run_id;
        let receipt = self.mutate(id, Some(epoch), |conn, run| {
            ensure!(
                task(conn, id, t.task_id)? == *t,
                "Stale criteria observation"
            );
            if Self::check_failure(conn, &run, t.task_id, sig, class)?.1 {
                return Ok(None);
            }
            let (did, _) = Self::receive_new(
                conn,
                run,
                t.task_id,
                DeliveryOutcome::PermissionDenied,
                DeliveryOptions {
                    attempt_id: Some(0),
                    role: "worker",
                    permission_request: Some(json!({"requested_permission":sig,
                        "target":revision, "reason":class.guidance()})),
                    ..Default::default()
                },
            )?;
            Ok(Some(did))
        })?;
        if let Some(did) = receipt {
            self.mark_delivery_acked(id, epoch, did)?;
        }
        Ok(())
    }

    fn check_failure(
        conn: &Connection,
        run: &RunRecord,
        task_id: i64,
        failure_sig: &str,
        class: FailureClass,
    ) -> Result<(i64, bool)> {
        let run_id = &run.run_id;
        let epoch = run.owner_epoch;
        let t = task(conn, run_id, task_id)?;
        ensure!(
            !matches!(
                t.status,
                TaskStatus::BlockedDecision | TaskStatus::Done | TaskStatus::Rejected
            ),
            InvariantViolationError(format!(
                "Cannot record check failure on blocked or terminal task {task_id}"
            ))
        );
        let count = if t.last_failure_sig.as_deref() == Some(failure_sig) {
            t.consecutive_failures + 1
        } else {
            1
        };
        let total = retry::note(conn, &t, class)?;
        let escalated = retry::escalates(count, total);
        let status = if escalated {
            TaskStatus::BlockedDecision
        } else {
            TaskStatus::Ready
        };
        conn.execute("UPDATE tasks SET consecutive_failures=?,last_failure_sig=?,status=?,verified_rev=NULL,pass_rev=NULL,pre_block_status=?
                WHERE run_id=? AND task_id=?", (count,failure_sig,status,escalated.then_some(TaskStatus::Ready),run_id,task_id))?;
        if escalated {
            open_decision(conn,run_id,task_id,"coordinator","new_scope_decision",&format!("task:{task_id}"),
                    &format!("{total} failures since verification ({count} consecutive with the same signature); reassess scope before retrying"))?;
        }
        trace(
            conn,
            run,
            "manager",
            "checkFailed",
            json!({"epoch":epoch,"taskId":task_id,"escalate":escalated}),
        )?;
        Ok((count, escalated))
    }

    // Only accepted non-PASS receipts enter the ledger. A newer review supersedes,
    // but does not resolve, its predecessor until this task has a certified PASS.
    pub(crate) fn findings(
        &self,
        id: &str,
        amendment: Option<(&TaskRecord, &str)>,
    ) -> Result<Vec<Value>> {
        let conn = self.connect()?;
        if !has_table(&conn, "turn_receipts")? {
            return Ok(Vec::new());
        }
        let mut stmt = conn.prepare(
            "SELECT a.task_id,a.attempt_id,
                    CASE WHEN receipt.findings IS NOT NULL THEN json_extract(o.payload_json,'$.launchRev') END,
                    receipt.findings,t.pass_rev,t.reported_rev,t.review_round,
                    MAX(a.attempt_id) OVER (PARTITION BY a.task_id)
             FROM attempts a JOIN outbox_actions o USING(run_id,action_id)
             LEFT JOIN turn_receipts receipt USING(run_id,action_id)
             JOIN tasks t ON t.run_id=a.run_id AND t.task_id=a.task_id
             WHERE a.run_id=?1 AND (?2 IS NULL OR a.task_id=?2) AND a.role='reviewer'
               AND a.outcome IN ('conditionalPass','requestChanges') ORDER BY a.attempt_id",
        )?;
        let worktree_root: String =
            conn.query_row("SELECT worktree_path FROM runs WHERE run_id=?", [id], |r| {
                r.get(0)
            })?;
        let mut rows = stmt.query((id, amendment.map(|(t, _)| t.task_id)))?;
        let mut ledger = Vec::new();
        while let Some(row) = rows.next()? {
            let (Some(rev), Some(data)) = (
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
            ) else {
                continue;
            };
            let attempt = row.get::<_, i64>(1)?;
            let reported = row.get::<_, Option<String>>(5)?;
            let status = if row.get::<_, Option<String>>(4)?.is_some() {
                "resolved"
            } else if attempt != row.get::<_, i64>(7)?
                || row.get::<_, i64>(6)? == 0
                || reported.is_some_and(|r| r != rev)
            {
                "stale"
            } else {
                "unresolved"
            };
            if amendment.is_some_and(|(_, candidate)| candidate != rev || status != "unresolved") {
                continue;
            }
            let parsed = serde_json::from_str::<Vec<Finding>>(&data)?;
            if parsed.len() > 12 {
                continue;
            }
            let task = task(&conn, id, row.get(0)?)?;
            for f in parsed.into_iter().filter(|f| f.in_scope(&task)) {
                if amendment.is_some() {
                    if f.regular_file(Path::new(&worktree_root)) {
                        ledger.push(json!(f));
                    }
                } else {
                    ledger.push(json!({"task_id":row.get::<_,i64>(0)?, "attempt_id":attempt,
                        "discovery_rev":rev, "finding":f, "status":status}));
                }
            }
        }
        Ok(ledger)
    }

    pub fn record_review_changes_requested(
        &self,
        run_id: &str,
        epoch: i64,
        task_id: i64,
        attempt_id: Option<i64>,
        verdict: &str,
    ) -> Result<(i64, bool)> {
        self.mutate(run_id, Some(epoch), |conn, run| {
            let t = task(conn,run_id,task_id)?;
            ensure!(t.status == TaskStatus::Verified, InvariantViolationError(format!("Cannot record review verdict in task status {}", t.status)));
            let round = t.review_round + 1;
            ensure!(round <= MAX_REVIEW_ROUNDS, InvariantViolationError("Review round cannot exceed 3".into()));
            let escalated = round >= MAX_REVIEW_ROUNDS;
            let status = if escalated { TaskStatus::BlockedDecision } else { TaskStatus::Ready };
            conn.execute("UPDATE tasks SET review_round=?,reported_rev=NULL,verified_rev=NULL,pass_rev=NULL,status=?,pre_block_status=?
                WHERE run_id=? AND task_id=?", (round,status,escalated.then_some(TaskStatus::Ready),run_id,task_id))?;
            if let Some(aid) = attempt_id {
                finish_attempt(conn, run_id, task_id, aid, "reviewer", None, verdict, &utc_now())?;
            }
            if escalated {
                open_decision(conn,run_id,task_id,"reviewer","new_scope_decision",&format!("task:{task_id}"),
                    &format!("No convergence after round {round} ({verdict})"))?;
            }
            trace(conn, &run, "manager", "reviewChanges", json!({"epoch":epoch,"taskId":task_id,"escalate":escalated}))?;
            Ok((round, escalated))
        })
    }

    pub fn complete_task(&self, run_id: &str, epoch: i64, task_id: i64) -> Result<TaskRecord> {
        self.mutate(run_id, Some(epoch), |conn, run| {
            ensure!(run.active_writer_attempt_id.is_none(), InvariantViolationError("Cannot complete task while a writer is active".into()));
            let mut t = task(conn, run_id, task_id)?;
            ensure!(!matches!(t.status,TaskStatus::Done | TaskStatus::Rejected),
                InvariantViolationError(format!("Task {task_id} is already terminal ({})",t.status)));
            ensure!(t.reported_rev.as_deref().is_some_and(|r| !r.is_empty()) && t.reported_rev == t.verified_rev && t.verified_rev == t.pass_rev,
                InvariantViolationError(format!("Task {task_id} lacks matching three-party evidence (reported={}, verified={}, pass={})",
                    t.reported_rev.as_deref().unwrap_or("None"), t.verified_rev.as_deref().unwrap_or("None"), t.pass_rev.as_deref().unwrap_or("None"))));
            ensure!(t.status == TaskStatus::Verified, "Task not verified");
            require_sessions(conn, run_id, true)?;
            evidence::require_review(conn, &run, task_id)?;
            conn.execute("UPDATE tasks SET status='done' WHERE run_id=? AND task_id=?", (run_id,task_id))?;
            t.status = TaskStatus::Done;
            trace(conn, &run, "manager", "completeTask", json!({"epoch":epoch,"taskId":task_id}))?;
            Ok(t)
        })
    }

    pub fn complete_run(&self, run_id: &str, epoch: i64) -> Result<RunRecord> {
        self.mutate(run_id, Some(epoch), |conn, run| {
            ensure!(!matches!(run.status,RunStatus::Completed | RunStatus::Cancelled),
                InvariantViolationError(format!("Cannot complete run in terminal state {}", run.status)));
            ensure!(run.active_writer_attempt_id.is_none(), InvariantViolationError("Cannot complete run while a writer is active".into()));
            ensure!(!conn.prepare("SELECT 1 FROM tasks WHERE run_id=? AND status!='done'")?.exists([run_id])?,
                InvariantViolationError("Cannot complete run while tasks remain unfinished or rejected".into()));
            require_sessions(conn, run_id, true)?;
            if let Some(rev) = evidence::managed_revision(conn, run_id, None)? {
                Self::require_candidate(conn, &run, &rev)
                    .context("Final candidate changed after PASS; revalidation required")?;
            }
            let updated = conn.query_row("UPDATE runs SET status='completed',completions=completions+1,updated_at=? WHERE run_id=? RETURNING *",
                (utc_now(),run_id),run_row)?;
            trace(conn, &updated, "manager", "completeRun", json!({"epoch":epoch}))?;
            Ok(updated)
        })
    }

    pub fn resolve_decision(
        &self,
        run_id: &str,
        task_id: i64,
        decision_id: i64,
        approved: bool,
        note: &str,
    ) -> Result<DecisionRecord> {
        let (decision, receipt) = self.mutate(run_id, None, |conn, run| {
            let status = if approved { "approved" } else { "rejected" };
            let dec = conn.query_row("UPDATE decisions SET status=?,resolution_note=?,resolved_at=?
                WHERE run_id=? AND task_id=? AND decision_id=? AND status='open' RETURNING *",
                (status,note,utc_now(),run_id,task_id,decision_id), decision_row).optional()?
                .ok_or_else(|| InvariantViolationError(format!("Decision {decision_id} is not open for task {task_id} in run {run_id}; list decisions again")))?;
            let t = task(conn,run_id,task_id)?;
            let mut restore_verified = false;
            let (effect, follow_up) = decision_controls::control(conn,&dec,&t)?;
            if t.status == TaskStatus::BlockedDecision {
                match (approved,effect.as_deref()) {
                    (false,_) => {
                        conn.execute("UPDATE tasks SET status='rejected',pre_block_status=NULL WHERE run_id=? AND task_id=?", (run_id,task_id))?;
                    }
                    (true,Some("new_scope")) => {
                        retry::clear(conn, run_id, task_id)?;
                        conn.execute("UPDATE tasks SET status='ready',review_round=0,consecutive_failures=0,last_failure_sig=NULL,
                            reported_rev=NULL,verified_rev=NULL,pass_rev=NULL,pre_block_status=NULL WHERE run_id=? AND task_id=?", (run_id,task_id))?;
                    }
                    (true,_) if t.pre_block_status.as_deref()==Some("verification") && matches!(dec.requested_permission.as_str(),"verification_resources" | "verification_unstable" | "settings_requirements" | "missing_evidence")
                        && t.reported_rev.as_deref()==Some(dec.target.as_str()) => {
                        // Keep the interrupted stage until verification succeeds or fails.
                        conn.execute("UPDATE tasks SET status='ready',pre_block_status='verification' WHERE run_id=? AND task_id=?", (run_id,task_id))?;
                    }
                    (true,Some("invalidate" | "resume_worker")) => {
                        if effect.as_deref() == Some("resume_worker") {
                            ensure!(!note.trim().is_empty(), "Document the timeout reconciliation before resuming");
                            ensure!(run.status == RunStatus::Active && run.turns_used < run.budget_max_turns
                                && launch_allowed(&run) && limits::stop(conn, run_id, Some((task_id,"worker")))?.is_none(),
                                "Run stopped or worker retry budget exhausted");
                            Self::require_candidate(conn, &run, &dec.target)?;
                        }
                        conn.execute("UPDATE tasks SET status='ready',reported_rev=NULL,verified_rev=NULL,pass_rev=NULL,pre_block_status=NULL
                            WHERE run_id=? AND task_id=?", (run_id,task_id))?;
                    }
                    (true,control) => {
                        restore_verified = t.pre_block_status.as_deref() == Some("verified") && t.verified_rev.is_some();
                        if restore_verified { evidence::require_review(conn, &run, task_id)?; }
                        let next = if restore_verified { TaskStatus::Verified } else { TaskStatus::Ready };
                        let reset = control == Some("reset_fallback");
                        conn.execute("UPDATE tasks SET status=?,pre_block_status=NULL,
                            worker_fallback_active=CASE WHEN ? THEN 0 ELSE worker_fallback_active END,
                            reviewer_fallback_active=CASE WHEN ? THEN 0 ELSE reviewer_fallback_active END WHERE run_id=? AND task_id=?",
                            (next,reset && dec.role != "reviewer",reset && dec.role == "reviewer",run_id,task_id))?;
                    }
                }
            }
            trace(conn, &run, "human", "resolveDecision", json!({"taskId":task_id,"approved":approved,"restoreVerified":restore_verified}))?;
            // Keep a single open decision, but never make an independently stopped task runnable in between.
            let mut receipt = None;
            if let Some(reason) = follow_up.filter(|_| approved && t.status == TaskStatus::BlockedDecision) {
                let epoch = run.owner_epoch;
                let (did, _) = Self::receive_new(conn,run,task_id,DeliveryOutcome::PermissionDenied,DeliveryOptions {
                    attempt_id:Some(0), role:&dec.role,
                    permission_request:Some(json!({"requested_permission":reason,"target":format!("task:{task_id}"),
                        "reason":"Resolve the independent stop from the audited turn before retrying"})),..Default::default()
                })?;
                receipt = Some((epoch,did));
            }
            Ok((dec, receipt))
        })?;
        if let Some((epoch, did)) = receipt {
            self.mark_delivery_acked(run_id, epoch, did)?;
        }
        Ok(decision)
    }

    pub fn cancel_run(&self, run_id: &str) -> Result<RunRecord> {
        let (current, deliveries) = self.mutate(run_id, None, |conn, run| {
            if run.status == RunStatus::Completed {
                return Ok((run, Vec::new()));
            }
            let updated = conn.query_row(
                "UPDATE runs SET status='cancelled',updated_at=? WHERE run_id=? RETURNING *",
                (utc_now(), run_id),
                run_row,
            )?;
            trace(conn, &updated, "human", "cancelRun", json!({}))?;
            Self::stop_reservations(conn, updated, "Cancelled before launch")
        })?;
        self.ack_interruptions(current, deliveries)
    }

    pub fn set_orca_attached(&self, run_id: &str, attached: bool) -> Result<RunRecord> {
        self.mutate(run_id, None, |conn, _| {
            let updated = conn.query_row(
                "UPDATE runs SET orca_attached=?,updated_at=? WHERE run_id=? RETURNING *",
                (attached, utc_now(), run_id),
                run_row,
            )?;
            trace(
                conn,
                &updated,
                "orca",
                if attached { "orcaAttach" } else { "orcaClose" },
                json!({}),
            )?;
            Ok(updated)
        })
    }

    pub fn record_write_attempt(
        &self,
        run_id: &str,
        actor: &str,
        task_id: i64,
        in_allowed_paths: bool,
        rev: &str,
    ) -> Result<bool> {
        self.mutate(run_id, None, |conn, run| {
            let allowed = actor == "worker"
                && matches!(run.status, RunStatus::Active | RunStatus::BudgetExhausted)
                && in_allowed_paths
                && run.active_writer_task_id == Some(task_id);
            trace(
                conn,
                &run,
                actor,
                "writeAttempt",
                json!({"taskId":task_id,"inAllowedPaths":in_allowed_paths,"rev":rev}),
            )?;
            Ok(allowed)
        })
    }
}

fn open_decision(
    conn: &Connection,
    run_id: &str,
    task_id: i64,
    role: &str,
    permission: &str,
    target: &str,
    reason: &str,
) -> Result<bool> {
    Ok(conn.execute("INSERT INTO decisions (run_id,task_id,status,role,requested_permission,target,reason,created_at)
        VALUES (?,?,'open',?,?,?,?,?) ON CONFLICT(run_id,task_id) WHERE status='open' DO NOTHING",
        (run_id,task_id,role,permission,target,reason,utc_now()))? == 1)
}

fn rate_reset(conn: &Connection, id: &str, aid: i64) -> Result<Option<String>> {
    Ok(conn.query_row("SELECT json_extract(usage,'$.rate_reset_at') FROM turn_receipts WHERE run_id=? AND action_id=?",
        (id,aid),|r| r.get(0))?)
}

fn apply_rate(
    conn: &Connection,
    id: &str,
    tid: i64,
    role: &str,
    activate: bool,
    wake: Option<&str>,
) -> Result<()> {
    if let Some(at) = wake {
        waits::timer(conn, id, tid, "rate_limit", at)?;
    }
    if role == "reviewer" {
        if activate {
            conn.execute(
                "UPDATE tasks SET reviewer_fallback_active=1 WHERE run_id=? AND task_id=?",
                (id, tid),
            )?;
        }
    } else {
        conn.execute(
            "UPDATE tasks SET status=CASE WHEN status='running' THEN 'ready' ELSE status END,
            worker_fallback_active=worker_fallback_active OR ? WHERE run_id=? AND task_id=?",
            (activate, id, tid),
        )?;
    }
    Ok(())
}

#[derive(Debug, thiserror::Error)]
#[error("Run-owned sessions block {0}; confirm their exits and resume the same run")]
pub(crate) struct SessionHold(&'static str);

pub(crate) fn require_sessions(conn: &Connection, id: &str, final_gate: bool) -> Result<()> {
    ensure!(
        !crate::session_ledger::sessions_block(conn, id, final_gate)?,
        SessionHold(if final_gate { "completion" } else { "review" })
    );
    Ok(())
}

pub(crate) fn launch_allowed(run: &RunRecord) -> bool {
    matches!(run.status, RunStatus::Active | RunStatus::BudgetExhausted)
        && !(run.budget_max_usd > 0.0 && run.cost_usd >= run.budget_max_usd)
}

fn finish_attempt(
    conn: &Connection,
    id: &str,
    tid: i64,
    aid: i64,
    role: &str,
    exit_code: Option<i64>,
    outcome: &str,
    now: &str,
) -> Result<()> {
    if role == "reviewer" {
        let process = conn.query_row(
            "SELECT pid,pid_start_time FROM attempts WHERE run_id=? AND attempt_id=? AND pid IS NOT NULL",
            (id, aid), |r| Ok((r.get(0)?, r.get::<_, Option<String>>(1)?)),
        ).optional()?;
        if let Some((pid, marker)) = process {
            ensure!(
                crate::process_fence::verify_process_exited(Some(pid), marker.as_deref())
                    .confirmed_exited,
                InvariantViolationError(format!("Reviewer attempt {aid} not confirmed exited"))
            );
        }
    }
    ensure!(
        conn.execute(
            "UPDATE attempts SET status='exited',exit_code=?,
             outcome=CASE WHEN ?2='exited_no_report' AND outcome='context_gap' THEN outcome ELSE ?2 END,ended_at=?3
             WHERE run_id=? AND attempt_id=? AND task_id=? AND role=?",
            (exit_code, outcome, now, id, aid, tid, role),
        )? == 1,
        InvariantViolationError(format!(
            "Attempt {aid} does not belong to {role} task {tid}"
        ))
    );
    Ok(())
}

fn apply_delivery(
    conn: &Connection,
    run: &RunRecord,
    tid: i64,
    outcome: DeliveryOutcome,
    options: &DeliveryOptions<'_>,
    now: &str,
    fields: &mut Value,
) -> Result<()> {
    let id = run.run_id.as_str();
    let attempt = options.attempt_id;
    let mut exit_code = options.exit_code;
    let mut attempt_outcome = None;
    if matches!(
        outcome,
        DeliveryOutcome::WorkerExited
            | DeliveryOutcome::PermissionDenied
            | DeliveryOutcome::RateLimited
    ) {
        let aid = attempt.ok_or_else(|| {
            InvariantViolationError(if outcome == DeliveryOutcome::WorkerExited {
                "workerExited requires attempt_id and rev".into()
            } else {
                format!("{outcome} requires attempt_id")
            })
        })?;
        fields["attempt"] = aid.into();
        if run.active_writer_attempt_id == Some(aid) && run.active_writer_task_id == Some(tid) {
            conn.execute("UPDATE runs SET active_writer_attempt_id=NULL,active_writer_task_id=NULL,updated_at=? WHERE run_id=?", (now,id))?;
        }
    }
    match outcome {
        DeliveryOutcome::WorkerExited => {
            let rev = options.rev.ok_or_else(|| {
                InvariantViolationError("workerExited requires attempt_id and rev".into())
            })?;
            // The supervisor audits paths before this receipt, including during recovery.
            conn.execute(
                "UPDATE tasks SET status='ready',reported_rev=?,pre_block_status=?
                WHERE run_id=? AND task_id=? AND status='running'",
                (
                    options.reported.then_some(rev),
                    options.reported.then_some("verification"),
                    id,
                    tid,
                ),
            )?;
            attempt_outcome = Some(if options.reported {
                "succeeded"
            } else {
                "exited_no_report"
            });
            fields["rev"] = rev.into();
            fields["reported"] = options.reported.into();
        }
        DeliveryOutcome::DiskVerified => {
            let rev = options
                .rev
                .ok_or_else(|| InvariantViolationError("diskVerified requires rev".into()))?;
            let current = task(conn, id, tid)?;
            evidence::proof(conn, run, &current, rev, Some(fields))?;
            ensure!(run.active_writer_attempt_id.is_none() && conn.execute("UPDATE tasks SET status='verified',verified_rev=?,pass_rev=NULL,consecutive_failures=0,last_failure_sig=NULL,pre_block_status=NULL
                    WHERE run_id=? AND task_id=? AND status='ready' AND pre_block_status='verification'", (rev,id,tid))? == 1,
                    InvariantViolationError("Task is not pending verification".into()));
            retry::clear(conn, id, tid)?;
            fields["rev"] = rev.into();
        }
        DeliveryOutcome::ReviewerPass => {
            let rev = options
                .rev
                .ok_or_else(|| InvariantViolationError("reviewerPass requires rev".into()))?;
            if task(conn, id, tid)?.status == TaskStatus::Verified {
                evidence::require_review(conn, run, tid)?;
            }
            let passed = conn.execute(
                "UPDATE tasks SET pass_rev=?1,review_round=MIN(review_round+1,?2)
                WHERE run_id=?3 AND task_id=?4 AND status='verified' AND verified_rev=?1",
                (rev, MAX_REVIEW_ROUNDS, id, tid),
            )?;
            if let Some(tree) = options.pass_tree.filter(|_| passed == 1) {
                evidence::record_pass_tree(conn, id, tid, rev, tree)?;
            }
            attempt_outcome = Some("pass");
            exit_code = Some(exit_code.unwrap_or(0));
            fields["rev"] = rev.into();
        }
        DeliveryOutcome::PermissionDenied => {
            conn.execute("UPDATE tasks SET status='blockedDecision',pre_block_status=CASE
                WHEN status='ready' AND pre_block_status='verification' THEN 'verification' ELSE status END
                WHERE run_id=? AND task_id=? AND status NOT IN ('blockedDecision','done','rejected')", (id,tid))?;
            let req = |key: &str| options.permission_request.as_ref()?.get(key)?.as_str();
            let permission = req("requested_permission").unwrap_or("unspecified");
            if open_decision(
                conn,
                id,
                tid,
                options.role,
                permission,
                req("target").unwrap_or(""),
                req("reason").unwrap_or("Permission denied under unattended role policy"),
            )? {
                decision_controls::record(conn, id, tid, permission, options)?;
                let category = match permission {
                    "missing_evidence" => Some(FailureClass::MissingEvidence),
                    "write_outside_allowed_paths" | "read_only_violation" => {
                        Some(FailureClass::Scope)
                    }
                    _ => None,
                };
                if let Some(category) = category {
                    failure_history::observed(conn, &task(conn, id, tid)?, category, options.rev)?;
                }
            }
            if attempt.is_some_and(|a| a > 0) {
                attempt_outcome = Some(match req("requested_permission") {
                    Some("reviewer_verdict_recovery") => "invalid_verdict",
                    Some("clarify_task") => "ambiguous",
                    Some("rate_limit_recovery") => "rate_limit",
                    Some("worker_timeout") => "worker_timeout",
                    Some(
                        "read_only_violation"
                        | "independent_session"
                        | "write_outside_allowed_paths",
                    ) => "policy_violation",
                    _ => "permission_denied",
                });
            }
        }
        DeliveryOutcome::RateLimited => {
            apply_rate(
                conn,
                id,
                tid,
                options.role,
                options.activate_fallback,
                options.rate_wake_at,
            )?;
            if attempt.is_some_and(|a| a > 0) {
                attempt_outcome = Some("rate_limit");
            }
        }
    }
    if let (Some(aid), Some(result)) = (attempt, attempt_outcome) {
        let role = match outcome {
            DeliveryOutcome::WorkerExited => "worker",
            DeliveryOutcome::ReviewerPass => "reviewer",
            _ => options.role,
        };
        finish_attempt(conn, id, tid, aid, role, exit_code, result, now)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace_export::{
        export_runtime_trace, replay_with_lean_checker, write_runtime_trace,
    };
    use std::sync::Barrier;
    use tempfile::{tempdir, TempDir};

    const ID: &str = "run-001";

    fn spec(task_id: i64) -> TaskSpec {
        TaskSpec {
            task_id,
            title: "Fix failing test".into(),
            spec: "Repair math.rs".into(),
            allowed_paths: vec!["src/math.rs".into(), "tests/math.rs".into()],
            dod_commands: vec![vec!["git".into(), "diff".into(), "--check".into()]],
            verification: None,
            depends_on: vec![],
        }
    }

    fn start(tasks: &[TaskSpec], turns: i64, usd: f64) -> Result<(TempDir, StateStore)> {
        let tmp = tempdir()?;
        let repo = tmp.path().join("repo");
        fs::create_dir(&repo)?;
        testing::init_repo(&repo)?;
        let store = StateStore::new(&tmp.path().join("external"), &[&repo])?;
        store.create_run(ID, &repo, &repo, "abc123", tasks, turns, usd, "mgr-1", None)?;
        Ok((tmp, store))
    }

    fn worker(store: &StateStore) -> Result<(OutboxRecord, AttemptRecord)> {
        let action = store
            .schedule_action(ID, 1, 1, ActionKind::WorkerTurn, None, None)?
            .unwrap();
        store.dispatch_action(ID, 1, action.action_id, "worker", "claude", "s", "m", None)
    }

    #[test]
    fn replayed_path_approval_never_consumes_the_next_stop() -> Result<()> {
        for lost_ack in [false, true] {
            let (_tmp, store) = start(&[spec(1)], 6, 2.0)?;
            let (action, attempt) = worker(&store)?;
            let turn = crate::adapters::TurnResult {
                status: "rate_limit".into(),
                ..Default::default()
            };
            store.settle(ID, 1, action.action_id, Some(true), 0.0, Some(&turn))?;
            store.receive_delivery_and_schedule(
                ID,
                1,
                1,
                1,
                DeliveryOutcome::PermissionDenied,
                DeliveryOptions {
                    attempt_id: Some(attempt.attempt_id),
                    activate_fallback: false,
                    permission_request: Some(
                        json!({"requested_permission":"write_outside_allowed_paths"}),
                    ),
                    ..Default::default()
                },
            )?;
            store.mark_delivery_acked(ID, 1, 1)?;
            let path = store.list_decisions(ID, true)?[0].decision_id;
            assert!(store
                .resolve_decision(ID, 2, path, true, "wrong task")
                .is_err());
            if lost_ack {
                let conn = store.connect()?;
                conn.execute_batch(
                    "CREATE TRIGGER lost_ack BEFORE UPDATE OF acked ON processed_deliveries
                    WHEN NEW.delivery_id=2 BEGIN SELECT RAISE(ABORT,'lost ACK'); END;",
                )?;
                let err = store
                    .resolve_decision(ID, 1, path, true, "path only")
                    .unwrap_err();
                assert!(err.to_string().contains("lost ACK"), "{err}");
                conn.execute_batch("DROP TRIGGER lost_ack")?;
            } else {
                let barrier = Barrier::new(2);
                let approve = || {
                    barrier.wait();
                    store.resolve_decision(ID, 1, path, true, "path only")
                };
                let (first, second) = std::thread::scope(|s| {
                    let handle = s.spawn(approve);
                    (approve(), handle.join().unwrap())
                });
                assert_ne!(first.is_ok(), second.is_ok());
                assert!(first
                    .err()
                    .or(second.err())
                    .unwrap()
                    .is::<InvariantViolationError>());
            }
            let open = store.list_decisions(ID, true)?;
            assert_eq!(open.len(), 1);
            assert_ne!(open[0].decision_id, path);
            assert_eq!(open[0].requested_permission, "rate_limit_recovery");
            for approve in [true, false] {
                assert!(store
                    .resolve_decision(ID, 1, path, approve, "stale")
                    .is_err());
            }
            assert_eq!(store.list_decisions(ID, true)?, open);
            assert_eq!(store.get_task(ID, 1)?.status, TaskStatus::BlockedDecision);
            store.resolve_decision(ID, 1, open[0].decision_id, true, "quota restored")?;
            assert_eq!(store.get_task(ID, 1)?.status, TaskStatus::Ready);
            assert_replay(&store)?;
        }
        Ok(())
    }

    #[test]
    fn upgrade_requires_evidence_for_legacy_decision_effects() -> Result<()> {
        for label in [
            "new_scope_decision",
            "candidate_changed",
            "read_only_violation",
            "rate_limit_recovery",
        ] {
            let (_dir, store) = start(&[spec(1)], 8, 2.0)?;
            let first = testing::report(&store, ID, 1)?;
            let (action, review) = verify_and_review(&store, 1, &first)?;
            store.reconcile_action(ID, 1, action.action_id, Some(true), 0.0)?;
            store.record_review_changes_requested(
                ID,
                1,
                1,
                Some(review.attempt_id),
                "requestChanges",
            )?;
            fs::write(_dir.path().join("repo/amendment"), "second")?;
            let second = testing::report(&store, ID, 1)?;
            let (action, review) = verify_and_review(&store, 1, &second)?;
            store.reconcile_action(ID, 1, action.action_id, Some(true), 0.0)?;
            store.receive_delivery_and_schedule(
                ID,
                1,
                3,
                1,
                DeliveryOutcome::PermissionDenied,
                DeliveryOptions {
                    role: "reviewer",
                    attempt_id: Some(review.attempt_id),
                    permission_request: Some(json!({"requested_permission":"tool"})),
                    ..Default::default()
                },
            )?;
            // Legacy harness labels were stored verbatim; no manager control accompanied these rows.
            store.connect()?.execute(
                "UPDATE decisions SET requested_permission=? WHERE status='open'",
                [label],
            )?;
            store.restart_manager(ID, "upgrade")?;
            store.resolve_decision(
                ID,
                1,
                store.list_decisions(ID, true)?[0].decision_id,
                true,
                "retry review",
            )?;
            let task = store.get_task(ID, 1)?;
            assert_eq!(
                (task.status, task.review_round, task.verified_rev.as_deref()),
                (TaskStatus::Verified, 1, Some(second.as_str()))
            );
            assert_replay(&store)?;
        }
        Ok(())
    }

    #[test]
    fn upgrade_blocks_interrupted_legacy_quota_receipt_only_until_resolved() -> Result<()> {
        let (_dir, store) = start(&[spec(1)], 6, 2.0)?;
        let (a, w) = worker(&store)?;
        store.reconcile_action(ID, 1, a.action_id, Some(true), 0.0)?;
        store.receive_delivery_and_schedule(
            ID,
            1,
            1,
            1,
            DeliveryOutcome::RateLimited,
            DeliveryOptions {
                attempt_id: Some(w.attempt_id),
                activate_fallback: false,
                ..Default::default()
            },
        )?;
        store.restart_manager(ID, "upgrade")?;
        assert_eq!(store.get_task(ID, 1)?.status, TaskStatus::BlockedDecision);
        let open = store.list_decisions(ID, true)?;
        assert_eq!(open[0].requested_permission, "rate_limit_recovery");
        store.resolve_decision(ID, 1, open[0].decision_id, true, "quota reset")?;
        store.restart_manager(ID, "later")?;
        assert_eq!(store.get_task(ID, 1)?.status, TaskStatus::Ready);
        assert_replay(&store)
    }

    #[test]
    fn session_and_accounting_roll_back_with_interrupted_settlement() -> Result<()> {
        let (_dir, store) = start(&[spec(1)], 5, 2.0)?;
        let (action, _) = worker(&store)?;
        let conn = store.connect()?;
        conn.execute_batch(
            "CREATE TRIGGER interrupt BEFORE UPDATE OF status ON outbox_actions
             WHEN NEW.status='confirmed' BEGIN SELECT RAISE(ABORT,'interrupted settlement'); END;",
        )?;
        let result = crate::adapters::TurnResult {
            status: "ambiguous".into(),
            session_id: Some("returned".into()),
            input_tokens: Some(17),
            ..Default::default()
        };
        let settle = || store.settle(ID, 1, action.action_id, Some(true), 0.25, Some(&result));
        assert!(settle()
            .unwrap_err()
            .to_string()
            .contains("interrupted settlement"));
        let attempt = &store.list_attempts(ID)?[0];
        assert!(attempt.session_id.is_none() && attempt.outcome.is_none());
        assert!(store.list_outbox(ID)?[0].external_session_id.is_none());
        assert_eq!(store.get_run(ID)?.cost_usd, 0.0);
        assert_eq!(store.limit_status(ID)?["tokens_used"], 0);
        conn.execute_batch("DROP TRIGGER interrupt")?;
        assert_eq!(settle()?.external_session_id.as_deref(), Some("returned"));
        let attempt = &store.list_attempts(ID)?[0];
        assert_eq!(attempt.session_id.as_deref(), Some("returned"));
        assert_eq!(attempt.outcome.as_deref(), Some("ambiguous"));
        assert_eq!(store.get_run(ID)?.cost_usd, 0.25);
        assert_eq!(store.limit_status(ID)?["tokens_used"], 17);
        Ok(())
    }

    fn worker_exited(
        store: &StateStore,
        epoch: i64,
        did: i64,
        aid: i64,
        rev: &str,
        reported: bool,
    ) -> Result<()> {
        let result = store.receive_delivery_and_schedule(
            ID,
            epoch,
            did,
            1,
            DeliveryOutcome::WorkerExited,
            DeliveryOptions {
                attempt_id: Some(aid),
                rev: Some(rev),
                reported,
                exit_code: Some(0),
                ..Default::default()
            },
        )?;
        assert_eq!(result, (true, None));
        Ok(())
    }

    fn verify_and_review(
        store: &StateStore,
        epoch: i64,
        rev: &str,
    ) -> Result<(OutboxRecord, AttemptRecord)> {
        let review = testing::certify(
            store,
            ID,
            1,
            Some((None, ActionKind::ReviewerTurn, Some(json!({"rev":rev})))),
        )?
        .unwrap();
        assert_eq!(review.payload, json!({"rev":rev}));
        store.dispatch_action(
            ID,
            epoch,
            review.action_id,
            "reviewer",
            "codex",
            "o3",
            "h",
            None,
        )
    }

    fn pass(store: &StateStore, epoch: i64, did: i64, aid: i64, rev: &str) -> Result<()> {
        store.receive_delivery_and_schedule(
            ID,
            epoch,
            did,
            1,
            DeliveryOutcome::ReviewerPass,
            DeliveryOptions {
                attempt_id: Some(aid),
                rev: Some(rev),
                ..Default::default()
            },
        )?;
        store.mark_delivery_acked(ID, epoch, did)?;
        Ok(())
    }

    fn assert_replay(store: &StateStore) -> Result<()> {
        let path = store.state_dir.join("traces/run trace.json");
        write_runtime_trace(store, ID, &path, None)?;
        let bytes = fs::read(&path)?;
        assert!(bytes.ends_with(b"\n"));
        let data: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(data["tasks"], json!([1]));
        assert_eq!(
            data["description"],
            "Exported Chaldea runtime trace for run run-001"
        );
        assert!(data["events"]
            .as_array()
            .unwrap()
            .iter()
            .all(|event| event.get("rev").is_none_or(Value::is_u64)));
        let checker = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../formal/.lake/build/bin")
            .join(format!("chaldea-trace{}", env::consts::EXE_SUFFIX));
        if checker.is_file() {
            let output = replay_with_lean_checker(&path, &checker)?;
            let stdout = String::from_utf8(output.stdout)?;
            assert!(
                output.status.success(),
                "{stdout}\n{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(stdout.contains("\"firstDivergence\":null"), "{stdout}");
        }
        Ok(())
    }

    #[test]
    fn slot_removal_excludes_workflow_handoff_and_session_writes() -> Result<()> {
        let tmp = tempdir()?;
        let store = StateStore::new(&tmp.path().join("state"), &[])?;
        let contender = StateStore::open_lock(store.manager_path(ID).with_extension("entry"))?;
        let conn = store.connect()?;
        conn.busy_timeout(Duration::ZERO)?;
        store.with_slot_release(ID, tmp.path(), || {
            assert!(matches!(
                contender.try_lock(),
                Err(fs::TryLockError::WouldBlock)
            ));
            assert!(store.manager_present(ID)?);
            let err = conn.execute_batch("BEGIN IMMEDIATE").unwrap_err();
            assert_eq!(
                err.sqlite_error_code(),
                Some(rusqlite::ErrorCode::DatabaseBusy)
            );
            Ok(())
        })?;
        assert!(!store.manager_present(ID)?);
        contender.try_lock()?;
        conn.execute_batch("BEGIN IMMEDIATE; ROLLBACK")?;
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn inherited_descriptors_do_not_extend_handoff_manager_or_probe_leases() -> Result<()> {
        let tmp = tempdir()?;
        let store = StateStore::new(&tmp.path().join("state"), &[])?;
        let entry = store.entry_lock(ID)?;
        let inherited_entry = entry.0.try_clone()?;
        let contender = StateStore::open_lock(store.manager_path(ID).with_extension("entry"))?;
        assert!(matches!(
            contender.try_lock(),
            Err(fs::TryLockError::WouldBlock)
        ));
        drop(entry);
        contender.try_lock()?;
        contender.unlock()?;

        let manager = store.manager_lock(ID)?;
        let inherited_manager = manager.0.try_clone()?;
        assert!(store.manager_present(ID)?);
        assert!(store.manager_lock(ID).is_err());
        drop(manager);
        assert!(!store.manager_present(ID)?);

        let probe = Lease::try_shared(fs::File::open(store.manager_path(ID))?)?.unwrap();
        let inherited_probe = probe.0.try_clone()?;
        assert!(store.manager_lock(ID).is_err());
        drop(probe);
        let _next = store.manager_lock(ID)?;
        drop((inherited_entry, inherited_manager, inherited_probe));
        Ok(())
    }

    #[test]
    fn refuses_internal_paths_bad_names_and_missing_existing_database() -> Result<()> {
        let root = tempdir()?;
        let repo = root.path().join("repo");
        fs::create_dir(&repo)?;
        for path in [&repo, &repo.join("state"), &repo.join("../repo/state")] {
            assert!(validate_state_dir(path, &[&repo])
                .unwrap_err()
                .is::<StatePathSecurityError>());
            assert!(StateStore::new(path, &[&repo])
                .unwrap_err()
                .is::<StatePathSecurityError>());
        }
        let external = root.path().join("nonexistent");
        for name in [
            "",
            "..",
            ".",
            "../escape.sqlite3",
            "..\\escape.sqlite3",
            "a/b",
        ] {
            assert!(StateStore::open(&external, &[], name, true)
                .unwrap_err()
                .is::<StatePathSecurityError>());
        }
        assert!(StateStore::open(&external, &[], DEFAULT_DB_FILENAME, false)
            .unwrap_err()
            .is::<InvariantViolationError>());
        assert!(!external.exists());
        let store = StateStore::new(&external, &[])?;
        assert!(store
            .create_run(
                ID,
                root.path(),
                &repo,
                "base",
                &[spec(1)],
                2,
                0.0,
                "mgr",
                None
            )
            .unwrap_err()
            .is::<StatePathSecurityError>());
        assert!(store.list_runs()?.is_empty());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&external)?.permissions().mode() & 0o777, 0o700);
            assert_eq!(
                fs::metadata(&store.db_path)?.permissions().mode() & 0o777,
                0o600
            );
        }
        Ok(())
    }

    #[test]
    fn refuses_state_inside_main_repository_from_linked_worktree() -> Result<()> {
        let root = tempdir()?;
        let main = root.path().join("main");
        fs::create_dir(&main)?;
        for args in [
            &["init"][..],
            &[
                "-c",
                "user.email=t@example.org",
                "-c",
                "user.name=T",
                "-c",
                "commit.gpgSign=false",
                "commit",
                "--allow-empty",
                "-m",
                "fixture",
            ],
            &["worktree", "add", "--detach", "../linked", "HEAD"],
        ] {
            let out = crate::disk_gate::git_command()
                .current_dir(&main)
                .args(args)
                .output()?;
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        let linked = root.path().join("linked");
        assert_eq!(resolve_git_common_root(&linked), Some(resolve(&main)?));
        assert!(validate_state_dir(&main.join("state"), &[&linked])
            .unwrap_err()
            .is::<StatePathSecurityError>());
        Ok(())
    }

    #[cfg(any(windows, unix))]
    #[test]
    fn rejects_linked_ancestors_database_and_sidecars_even_after_open() -> Result<()> {
        fn link(parent: &Path, name: &str) -> Result<()> {
            #[cfg(unix)]
            std::os::unix::fs::symlink("target", parent.join(name))?;
            #[cfg(windows)]
            {
                let out = std::process::Command::new("cmd.exe")
                    .current_dir(parent)
                    .args(["/D", "/C", "mklink", "/J", name, "target"])
                    .output()?;
                assert!(
                    out.status.success(),
                    "{}",
                    String::from_utf8_lossy(&out.stderr)
                );
            }
            Ok(())
        }
        let tmp = tempdir()?;
        fs::create_dir(tmp.path().join("target"))?;
        link(tmp.path(), "linked")?;
        let (_run, store) = start(&[spec(1)], 2, 0.0)?;
        let target = tmp.path().join("target/trace.json");
        fs::write(&target, b"keep")?;
        for name in ["linked", "linked/trace.json", "linked/nested/trace.json"] {
            assert!(
                write_runtime_trace(&store, ID, &tmp.path().join(name), None)
                    .unwrap_err()
                    .is::<StatePathSecurityError>()
            );
        }
        assert_eq!(fs::read(&target)?, b"keep");
        assert!(!tmp.path().join("target/nested").exists());
        #[cfg(unix)]
        {
            let alias = tmp.path().join("alias");
            std::os::unix::fs::symlink(&store.db_path, &alias)?;
            assert!(write_runtime_trace(&store, ID, &alias, None).is_err());
            assert!(alias.is_symlink());
            assert_eq!(store.get_run(ID)?.run_id, ID);
        }
        assert!(StateStore::new(&tmp.path().join("linked/state"), &[])
            .unwrap_err()
            .is::<StatePathSecurityError>());
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let state = tmp.path().join(format!("state{suffix}"));
            let store = StateStore::new(&state, &[])?;
            fs::create_dir(state.join("target"))?;
            if suffix.is_empty() {
                fs::rename(&store.db_path, state.join("original"))?;
            }
            link(&state, &format!("{DEFAULT_DB_FILENAME}{suffix}"))?;
            assert!(store
                .list_runs()
                .unwrap_err()
                .is::<StatePathSecurityError>());
            assert!(StateStore::new(&state, &[])
                .unwrap_err()
                .is::<StatePathSecurityError>());
        }
        Ok(())
    }

    #[test]
    fn trace_export_protects_sqlite_files_and_replaces_regular_output_atomically() -> Result<()> {
        let (tmp, store) = start(&[spec(1)], 2, 0.0)?;
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let path = sqlite_path(&store.db_path, suffix);
            if !suffix.is_empty() {
                assert!(write_runtime_trace(&store, ID, &path, None).is_err());
                assert!(!path.exists());
                fs::write(&path, b"sidecar")?;
            }
            let original = fs::read(&path)?;
            let alias = tmp.path().join("alias");
            fs::hard_link(&path, &alias)?;
            for dest in [&path, &alias] {
                assert!(write_runtime_trace(&store, ID, dest, None)
                    .unwrap_err()
                    .is::<StatePathSecurityError>());
                assert_eq!(fs::read(dest)?, original);
            }
            fs::remove_file(alias)?;
            if !suffix.is_empty() {
                fs::remove_file(path)?;
            }
        }
        #[cfg(windows)]
        for name in [
            "CHALDEA-RUNTIME.SQLITE3",
            "chaldea-runtime.sqlite3:stream",
            "chaldea-runtime.sqlite3-wal.",
        ] {
            assert!(write_runtime_trace(&store, ID, &store.state_dir.join(name), None).is_err());
        }
        let path = tmp.path().join("trace.json");
        fs::write(&path, b"old trace")?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
            // Permit truncation but deny replacement: a failed rename must preserve the old bytes.
            let old = fs::File::options()
                .read(true)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .open(&path)?;
            assert!(write_runtime_trace(&store, ID, &path, None).is_err());
            assert_eq!(std::io::read_to_string(old)?, "old trace");
        }
        #[cfg(unix)]
        let old = fs::File::open(&path)?;
        assert_eq!(write_runtime_trace(&store, ID, &path, None)?, path);
        #[cfg(unix)]
        assert_eq!(std::io::read_to_string(old)?, "old trace");
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(path)?)?["tasks"],
            json!([1])
        );
        Ok(())
    }

    #[test]
    fn scheduling_rejects_injected_receipts_and_arrays_before_charge() -> Result<()> {
        let (_tmp, store) = start(&[spec(1)], 5, 5.0)?;
        for data in [
            json!([]),
            json!({"findings":[]}),
            json!({"usage":{}}),
            json!({"launchRev":"untrusted"}),
        ] {
            assert!(store
                .schedule_action(ID, 1, 1, ActionKind::WorkerTurn, None, Some(data))
                .is_err());
        }
        assert_eq!(store.get_run(ID)?.turns_used, 0);
        Ok(())
    }

    #[test]
    fn rejected_decision_never_completes_a_task_or_run() -> Result<()> {
        let (_tmp, store) = start(&[spec(1)], 5, 5.0)?;
        let (a, att) = worker(&store)?;
        store.reconcile_action(ID, 1, a.action_id, Some(true), 0.0)?;
        store.receive_delivery_and_schedule(ID,1,1,1,DeliveryOutcome::PermissionDenied,DeliveryOptions {
            attempt_id:Some(att.attempt_id),
            permission_request:Some(json!({"role":"worker","requested_permission":"write","target":"x","reason":"denied"})),
            ..Default::default()
        })?;
        let decision = store.resolve_decision(
            ID,
            1,
            store.list_decisions(ID, true)?[0].decision_id,
            false,
            "Denied by operator",
        )?;
        assert_eq!(decision.status, "rejected");
        assert_eq!(store.get_task(ID, 1)?.status, TaskStatus::Rejected);
        assert!(store
            .complete_task(ID, 1, 1)
            .unwrap_err()
            .is::<InvariantViolationError>());
        assert!(store
            .complete_run(ID, 1)
            .unwrap_err()
            .is::<InvariantViolationError>());
        assert_eq!(store.get_run(ID)?.completions, 0);
        assert_replay(&store)
    }

    #[test]
    fn review_rework_check_failure_and_usd_cap_replay() -> Result<()> {
        let (_tmp, store) = start(&[spec(1)], 6, 1.0)?;
        let (a1, w1) = worker(&store)?;
        store.reconcile_action(ID, 1, a1.action_id, Some(true), 0.2)?;
        let first = testing::revision(&store, ID)?;
        worker_exited(&store, 1, 1, w1.attempt_id, &first, true)?;
        let (r1, review1) = verify_and_review(&store, 1, &first)?;
        store.reconcile_action(ID, 1, r1.action_id, Some(true), 0.0)?;
        assert_eq!(
            store.record_review_changes_requested(
                ID,
                1,
                1,
                Some(review1.attempt_id),
                "requestChanges"
            )?,
            (1, false)
        );
        assert_eq!(store.record_check_failure(ID, 1, 1, "sig-1")?, (1, false));
        let (a2, w2) = worker(&store)?;
        store.reconcile_action(ID, 1, a2.action_id, Some(true), 0.3)?;
        fs::write(_tmp.path().join("repo/amendment"), "second")?;
        let second = testing::revision(&store, ID)?;
        worker_exited(&store, 1, 3, w2.attempt_id, &second, true)?;
        let (r2, review2) = verify_and_review(&store, 1, &second)?;
        store.reconcile_action(ID, 1, r2.action_id, Some(true), 0.6)?;
        assert_eq!(store.get_run(ID)?.status, RunStatus::BudgetExhausted);
        assert!(store
            .schedule_action(ID, 1, 1, ActionKind::CoordinatorTurn, None, None)?
            .is_none());
        pass(&store, 1, 5, review2.attempt_id, &second)?;
        assert_eq!(store.complete_task(ID, 1, 1)?.review_round, 2);
        assert_eq!(store.complete_run(ID, 1)?.status, RunStatus::Completed);
        assert_replay(&store)
    }

    #[test]
    fn ack_requires_persisted_delivery_and_duplicates_are_inert() -> Result<()> {
        let (_tmp, store) = start(&[spec(1)], 5, 5.0)?;
        assert!(store
            .mark_delivery_acked(ID, 1, 99)
            .unwrap_err()
            .is::<InvariantViolationError>());
        let (a, w) = worker(&store)?;
        store.reconcile_action(ID, 1, a.action_id, Some(true), 0.0)?;
        worker_exited(&store, 1, 1, w.attempt_id, "rev-a", true)?;
        store.mark_delivery_acked(ID, 1, 1)?;
        let before = store.read_raw_trace_events(ID)?;
        store.mark_delivery_acked(ID, 1, 1)?;
        let duplicate = store.receive_delivery_and_schedule(
            ID,
            1,
            1,
            1,
            DeliveryOutcome::WorkerExited,
            DeliveryOptions {
                attempt_id: Some(w.attempt_id),
                rev: Some("rev-a"),
                reported: true,
                next_action: Some((Some(99), ActionKind::ReviewerTurn, None)),
                ..Default::default()
            },
        )?;
        assert_eq!(duplicate, (false, None));
        assert_eq!(store.read_raw_trace_events(ID)?, before);
        assert_eq!(store.list_outbox(ID)?.len(), 1);
        Ok(())
    }

    #[test]
    fn restart_fences_old_epoch_and_held_task_cannot_reschedule() -> Result<()> {
        let (_tmp, store) = start(&[spec(1)], 5, 5.0)?;
        let (a, att) = worker(&store)?;
        assert_eq!(a.status, OutboxStatus::DispatchedUnknown);
        assert_eq!(store.restart_manager(ID, "mgr-2")?.owner_epoch, 2);
        assert!(store
            .reconcile_action(ID, 1, a.action_id, Some(true), 0.0)
            .unwrap_err()
            .is::<StaleEpochError>());
        assert!(store.heartbeat(ID, 1).unwrap_err().is::<StaleEpochError>());
        assert!(store
            .receive_delivery_and_schedule(
                ID,
                1,
                1,
                1,
                DeliveryOutcome::WorkerExited,
                DeliveryOptions::default()
            )
            .unwrap_err()
            .is::<StaleEpochError>());
        assert!(store.mark_delivery_acked(ID, 2, 1).is_err());
        assert_eq!(
            store
                .reconcile_action(ID, 2, a.action_id, None, 0.0)?
                .status,
            OutboxStatus::ReconcileHold
        );
        assert!(store
            .dispatch_action(ID, 2, a.action_id, "worker", "claude", "s", "m", None)
            .unwrap_err()
            .is::<InvariantViolationError>());
        worker_exited(&store, 2, 1, att.attempt_id, "rev-x", false)?;
        assert!(store
            .schedule_action(ID, 2, 1, ActionKind::WorkerTurn, None, None)?
            .is_none());
        assert_replay(&store)
    }

    #[test]
    fn single_writer_exclusion_cancel_and_turn_cap() -> Result<()> {
        let (_tmp, store) = start(&[spec(1), spec(2)], 5, 5.0)?;
        let a = store
            .schedule_action(ID, 1, 1, ActionKind::WorkerTurn, None, None)?
            .unwrap();
        let b = store
            .schedule_action(ID, 1, 2, ActionKind::WorkerTurn, None, None)?
            .unwrap();
        store.dispatch_action(ID, 1, a.action_id, "worker", "claude", "s", "m", None)?;
        assert!(store
            .dispatch_action(ID, 1, b.action_id, "worker", "claude", "s", "m", None)
            .unwrap_err()
            .is::<InvariantViolationError>());
        assert_eq!(store.list_attempts(ID)?.len(), 1);
        let (_tmp2, cap) = start(&[spec(1)], 1, 0.0)?;
        assert!(cap
            .schedule_action(ID, 1, 1, ActionKind::WorkerTurn, None, None)?
            .is_some());
        assert_eq!(cap.get_run(ID)?.status, RunStatus::BudgetExhausted);
        assert!(cap
            .schedule_action(ID, 1, 1, ActionKind::CoordinatorTurn, None, None)?
            .is_none());
        let (_tmp3, cancel) = start(&[spec(1)], 5, 5.0)?;
        assert_eq!(cancel.cancel_run(ID)?.status, RunStatus::Cancelled);
        assert!(cancel
            .schedule_action(ID, 1, 1, ActionKind::WorkerTurn, None, None)?
            .is_none());
        Ok(())
    }

    #[test]
    fn full_cycle_restarts_and_exports_matching_lean_trace() -> Result<()> {
        let (_tmp, store) = start(&[spec(1)], 4, 5.0)?;
        let (a, w) = worker(&store)?;
        let rev = testing::revision(&store, ID)?;
        assert!(store.record_write_attempt(ID, "worker", 1, true, &rev)?);
        assert!(!store.record_write_attempt(ID, "worker", 1, false, "rev-bad")?);
        assert!(!store.record_write_attempt(ID, "reviewer", 1, true, "rev-bad2")?);
        store.record_attempt_process(ID, 1, w.attempt_id, Some(73), Some("start"), None)?;
        store.record_attempt_process(ID, 1, w.attempt_id, None, None, Some("sess"))?;
        let confirmed = store.reconcile_action(ID, 1, a.action_id, Some(true), 0.0)?;
        assert_eq!(confirmed.external_session_id.as_deref(), Some("sess"));
        assert_eq!(store.list_attempts(ID)?[0].pid, Some(73));
        store.restart_manager(ID, "mgr-2")?;
        worker_exited(&store, 2, 1, w.attempt_id, &rev, true)?;
        store.mark_delivery_acked(ID, 2, 1)?;
        let (review, r) = verify_and_review(&store, 2, &rev)?;
        store.reconcile_action(ID, 2, review.action_id, Some(true), 0.0)?;
        pass(&store, 2, 3, r.attempt_id, &rev)?;
        store.complete_task(ID, 2, 1)?;
        assert_eq!(store.complete_run(ID, 2)?.completions, 1);
        assert!(store.complete_run(ID, 2).is_err());
        assert_eq!(store.cancel_run(ID)?.status, RunStatus::Completed);
        let trace = export_runtime_trace(&store, ID, None)?;
        assert_eq!(trace["tasks"], json!([1]));
        assert_eq!(
            trace["events"][0],
            json!({"from":"manager","ev":"scheduleAction","epoch":1,"actionId":1,"taskId":1,"kind":"workerTurn","claim":"active"})
        );
        assert_eq!(trace["events"][2]["rev"], 1);
        assert_eq!(trace["events"][3]["rev"], 2);
        assert_eq!(trace["events"][4]["rev"], 3);
        assert_eq!(trace["events"][7]["rev"], 1);
        assert_replay(&store)
    }

    #[test]
    fn restart_preserves_proof_and_rejects_missing_stale_or_corrupt_evidence() -> Result<()> {
        let (_tmp, store) = start(&[spec(1)], 4, 0.0)?;
        let rev = testing::report(&store, ID, 1)?;
        let conn = store.connect()?;
        let force = |r: &str| {
            conn.execute(
                "UPDATE tasks SET status='verified',verified_rev=? WHERE run_id=? AND task_id=1",
                (r, ID),
            )
        };
        assert!(force(&rev).is_err());
        testing::certify(&store, ID, 1, None)?;
        assert!(force("old-revision").is_err());
        let run = store.restart_manager(ID, "replacement")?;
        evidence::require_review(&conn, &run, 1)?;
        let tasks = store.list_tasks(ID)?;
        let receipts = store.check_receipts(&run, &tasks)?;
        assert_eq!(receipts[0]["verdict"], "PASS");
        assert_eq!(receipts[0]["revision"], rev);
        assert!(receipts[0].get("stdout").is_none());
        conn.execute(
            "UPDATE verification_proofs SET results='[]' WHERE run_id=?",
            [ID],
        )?;
        assert_eq!(store.check_receipts(&run, &tasks)?[0]["verdict"], "BLOCKED");
        assert!(store
            .schedule_action(ID, run.owner_epoch, 1, ActionKind::ReviewerTurn, None, None)
            .is_err());
        assert_eq!(store.get_run(ID)?.turns_used, 1);
        Ok(())
    }

    #[test]
    fn failed_next_action_rolls_back_delivery_task_budget_and_trace() -> Result<()> {
        let (_tmp, store) = start(&[spec(1)], 3, 0.0)?;
        let rev = testing::report(&store, ID, 1)?;
        let prior = store.read_raw_trace_events(ID)?;
        assert!(store
            .receive_delivery_and_schedule(
                ID,
                1,
                101,
                1,
                DeliveryOutcome::DiskVerified,
                DeliveryOptions {
                    rev: Some(&rev),
                    next_action: Some((None, ActionKind::ReviewerTurn, None)),
                    ..Default::default()
                }
            )
            .is_err());
        let delivery = |aid| {
            testing::certify(
                &store,
                ID,
                1,
                Some((Some(aid), ActionKind::ReviewerTurn, None)),
            )
        };
        assert!(delivery(-1).is_err());
        assert_eq!(store.get_task(ID, 1)?.status, TaskStatus::Ready);
        assert_eq!(store.get_run(ID)?.turns_used, 1);
        assert_eq!(store.read_raw_trace_events(ID)?, prior);
        assert!(store.mark_delivery_acked(ID, 1, 101).is_err());
        assert_eq!(delivery(10)?.unwrap().action_id, 10);
        assert_eq!(store.read_raw_trace_events(ID)?.len(), prior.len() + 2);
        assert_replay(&store)
    }

    #[test]
    fn concurrent_dispatch_and_duplicate_delivery_have_one_winner() -> Result<()> {
        let (_tmp, store) = start(&[spec(1), spec(2)], 5, 0.0)?;
        for tid in [1, 2] {
            store.schedule_action(ID, 1, tid, ActionKind::WorkerTurn, Some(tid), None)?;
        }
        let barrier = Barrier::new(2);
        let dispatch = |id| {
            barrier.wait();
            store.dispatch_action(ID, 1, id, "worker", "claude", "s", "m", None)
        };
        std::thread::scope(|s| -> Result<()> {
            let left = s.spawn(|| dispatch(1));
            let right = dispatch(2);
            let left = left.join().unwrap();
            let err = match (left, right) {
                (Err(e), Ok(_)) | (Ok(_), Err(e)) => e,
                _ => panic!("exactly one writer must acquire the lock"),
            };
            assert!(err.is::<InvariantViolationError>(), "{err}");
            Ok(())
        })?;
        let attempts = store.list_attempts(ID)?;
        assert_eq!(attempts.len(), 1);
        let winner = &attempts[0];
        store.reconcile_action(ID, 1, winner.action_id, Some(true), 0.0)?;
        let deliver = || {
            barrier.wait();
            store.receive_delivery_and_schedule(
                ID,
                1,
                1,
                winner.task_id,
                DeliveryOutcome::WorkerExited,
                DeliveryOptions {
                    attempt_id: Some(winner.attempt_id),
                    rev: Some("r"),
                    reported: true,
                    next_action: Some((None, ActionKind::CoordinatorTurn, None)),
                    ..Default::default()
                },
            )
        };
        std::thread::scope(|s| -> Result<()> {
            let other = s.spawn(deliver);
            let (accepted, action) = deliver()?;
            let (second, other_action) = other.join().unwrap()?;
            assert_ne!(accepted, second);
            assert_eq!(accepted, action.is_some());
            assert_eq!(second, other_action.is_some());
            Ok(())
        })?;
        assert_eq!(store.get_run(ID)?.turns_used, 3);
        assert_eq!(store.list_outbox(ID)?.len(), 3);
        assert_eq!(
            store
                .read_raw_trace_events(ID)?
                .iter()
                .filter(|ev| ev["ev"] == "receiveDelivery")
                .count(),
            1
        );
        Ok(())
    }

    #[test]
    fn concurrent_runs_share_a_writer_fence_until_exit_even_after_cancel() -> Result<()> {
        let (tmp, store) = start(&[spec(1)], 4, 0.0)?;
        let repo = tmp.path().join("repo");
        let other = tmp.path().join("other");
        fs::create_dir(&other)?;
        store.create_run(
            "alias",
            &repo,
            &repo.join("../repo"),
            "base",
            &[spec(1)],
            4,
            0.0,
            "mgr",
            None,
        )?;
        store.create_run(
            "other",
            &repo,
            &other,
            "base",
            &[spec(1)],
            4,
            0.0,
            "mgr",
            None,
        )?;
        for id in [ID, "alias", "other"] {
            store.schedule_action(id, 1, 1, ActionKind::WorkerTurn, Some(1), None)?;
        }
        let dispatch = |id| store.dispatch_action(id, 1, 1, "worker", "claude", "s", "m", None);
        let barrier = Barrier::new(2);
        let (winner, blocked) = std::thread::scope(|scope| {
            let left = scope.spawn(|| {
                barrier.wait();
                dispatch(ID)
            });
            barrier.wait();
            let right = dispatch("alias");
            match (left.join().unwrap(), right) {
                (Ok(_), Err(e)) if e.is::<InvariantViolationError>() => (ID, "alias"),
                (Err(e), Ok(_)) if e.is::<InvariantViolationError>() => ("alias", ID),
                _ => panic!("only one run may dispatch a writer to the same worktree"),
            }
        });
        dispatch("other")?;
        store.schedule_action(blocked, 1, 1, ActionKind::CoordinatorTurn, Some(2), None)?;
        assert!(store
            .dispatch_action(blocked, 1, 2, "worker", "claude", "s", "m", None)
            .unwrap_err()
            .is::<InvariantViolationError>());
        store.cancel_run(winner)?;
        assert!(dispatch(blocked)
            .unwrap_err()
            .is::<InvariantViolationError>());
        let mut child = crate::disk_gate::git_command()
            .args(["hash-object", "--stdin"])
            .current_dir(&repo)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        store.record_attempt_process(winner, 1, 1, Some(child.id()), None, None)?;
        assert!(dispatch(blocked)
            .unwrap_err()
            .is::<InvariantViolationError>());
        assert!(store.list_attempts(blocked)?.is_empty());
        assert_eq!(
            store.list_outbox(blocked)?[0].status,
            OutboxStatus::Prepared
        );
        assert!(child.wait()?.success());
        store.receive_delivery_and_schedule(
            winner,
            1,
            1,
            1,
            DeliveryOutcome::WorkerExited,
            DeliveryOptions {
                attempt_id: Some(1),
                rev: Some("r"),
                ..Default::default()
            },
        )?;
        dispatch(blocked)?;
        Ok(())
    }

    #[test]
    fn review_and_writer_exclude_each_other_through_observation_in_either_order() -> Result<()> {
        for review_first in [false, true] {
            let (tmp, store) = start(&[spec(1), spec(2)], 4, 0.0)?;
            let repo = tmp.path().join("repo");
            store.create_run(
                "writer",
                &repo,
                &repo.join("../repo"),
                "base",
                &[spec(1)],
                4,
                0.0,
                "mgr",
                None,
            )?;
            testing::report(&store, ID, 1)?;
            testing::certify(
                &store,
                ID,
                1,
                Some((Some(1), ActionKind::ReviewerTurn, None)),
            )?;
            store.schedule_action("writer", 1, 1, ActionKind::WorkerTurn, Some(1), None)?;
            let dispatch =
                |id, role| store.dispatch_action(id, 1, 1, role, "codex", "m", "h", None);
            for (id, role) in [(ID, "worker"), (ID, "coordinator"), ("writer", "reviewer")] {
                assert!(dispatch(id, role)
                    .unwrap_err()
                    .is::<InvariantViolationError>());
            }
            let review = || dispatch(ID, "reviewer");
            let write = || dispatch("writer", "worker");
            if !review_first {
                write()?;
                store.reconcile_action("writer", 1, 1, Some(true), 0.0)?;
                assert!(review().unwrap_err().is::<InvariantViolationError>());
                assert_eq!(store.list_attempts(ID)?.len(), 1);
                assert_eq!(store.list_attempts(ID)?[0].role, "worker");
                store.receive_delivery_and_schedule(
                    "writer",
                    1,
                    1,
                    1,
                    DeliveryOutcome::WorkerExited,
                    DeliveryOptions {
                        attempt_id: Some(1),
                        rev: Some("rev"),
                        ..Default::default()
                    },
                )?;
                review()?;
                continue;
            }
            let (_, attempt) = review()?;
            assert!(write().unwrap_err().is::<InvariantViolationError>());
            store.reconcile_action(ID, 1, 1, Some(true), 0.0)?;
            // A delivery for a different role or task must not release this review.
            for (tid, outcome) in [
                (1, DeliveryOutcome::WorkerExited),
                (2, DeliveryOutcome::ReviewerPass),
            ] {
                assert!(store
                    .receive_delivery_and_schedule(
                        ID,
                        1,
                        2,
                        tid,
                        outcome,
                        DeliveryOptions {
                            attempt_id: Some(attempt.attempt_id),
                            rev: Some("rev"),
                            ..Default::default()
                        }
                    )
                    .unwrap_err()
                    .is::<InvariantViolationError>());
            }
            assert!(write().unwrap_err().is::<InvariantViolationError>());
            assert_eq!(
                store.list_outbox("writer")?[0].status,
                OutboxStatus::Prepared
            );
            assert!(store.list_attempts("writer")?.is_empty());
            assert_eq!(
                store.record_review_changes_requested(
                    ID,
                    1,
                    1,
                    Some(attempt.attempt_id),
                    "requestChanges"
                )?,
                (1, false)
            );
            write()?;
        }
        Ok(())
    }

    #[test]
    fn moved_rollback_database_is_rejected_before_any_journal_change() -> Result<()> {
        let (tmp, store) = start(&[spec(1)], 4, 0.0)?;
        Connection::open(&store.db_path)?.execute_batch("PRAGMA journal_mode=DELETE;")?;
        let moved = tmp.path().join("repo/state");
        fs::create_dir(&moved)?;
        let db = moved.join(DEFAULT_DB_FILENAME);
        // Move just the rollback database, without the external initialization lock.
        fs::rename(&store.db_path, &db)?;
        let before = fs::read(&db)?;
        let reopened = StateStore::open(&moved, &[], DEFAULT_DB_FILENAME, false)?;
        assert!(reopened
            .validate_run_isolation(ID, &[])
            .unwrap_err()
            .is::<StatePathSecurityError>());
        assert_eq!(fs::read(&db)?, before);
        assert_eq!(fs::read_dir(&moved)?.count(), 1);
        Ok(())
    }

    #[test]
    fn isolation_reads_committed_wal_without_touching_source_or_creating_shm() -> Result<()> {
        let (tmp, store) = start(&[spec(1)], 4, 0.0)?;
        let writer = store.connect()?;
        let moved = tmp.path().join("moved");
        writer.execute_batch("PRAGMA wal_autocheckpoint=0;")?;
        writer.execute(
            "UPDATE runs SET owner_epoch=8,worktree_path=? WHERE run_id=?",
            (moved.to_str().unwrap(), ID),
        )?;
        let wal = sqlite_path(&store.db_path, "-wal");
        let db_bytes = fs::read(&store.db_path)?;
        let wal_bytes = fs::read(&wal)?;
        assert!(!wal_bytes.is_empty());
        for dir in [&moved, &tmp.path().join("external-copy")] {
            fs::create_dir(dir)?;
            let db = dir.join(DEFAULT_DB_FILENAME);
            let copy_wal = sqlite_path(&db, "-wal");
            fs::write(&db, &db_bytes)?;
            fs::write(&copy_wal, &wal_bytes)?;
            let shm = sqlite_path(&db, "-shm");
            if dir == &moved {
                fs::write(&shm, b"must not be rebuilt")?;
            }
            let reopened = StateStore::open(dir, &[], DEFAULT_DB_FILENAME, false)?;
            let result = reopened.validate_run_isolation(ID, &[]);
            assert_eq!(fs::read(&db)?, db_bytes);
            assert_eq!(fs::read(&copy_wal)?, wal_bytes);
            if dir == &moved {
                assert!(result.unwrap_err().is::<StatePathSecurityError>());
                assert_eq!(fs::read(&shm)?, b"must not be rebuilt");
            } else {
                assert!(!shm.exists());
                assert_eq!(result?.owner_epoch, 8);
                assert_eq!(reopened.get_run(ID)?.owner_epoch, 8);
            }
        }
        Ok(())
    }

    #[test]
    fn reopens_existing_schema_without_migration_and_rechecks_stored_roots() -> Result<()> {
        let tmp = tempdir()?;
        let state = tmp.path().join("external");
        fs::create_dir(&state)?;
        let repo = tmp.path().join("repo");
        fs::create_dir(&repo)?;
        let db = state.join(DEFAULT_DB_FILENAME);
        let conn = Connection::open(&db)?;
        conn.execute_batch(SCHEMA)?;
        conn.execute_batch("DROP TABLE run_settings")?;
        conn.execute("INSERT INTO runs (run_id,repo_root,worktree_path,base_rev,budget_max_turns,budget_max_usd,
            owner_epoch,owner_id,lease_heartbeat_at,status,created_at,updated_at)
            VALUES (?1,?2,?2,'abc',4,0.0,7,'owner','ts','active','ts','ts')",(ID,repo.to_str().unwrap()))?;
        conn.execute(r#"INSERT INTO tasks (run_id,task_id,title,spec,allowed_paths_json,dod_commands_json,depends_on_json,status)
            VALUES (?,1,'hello','s','["\ud55c\uae00", "a.rs"]','[["cargo", "test"]]','[]','ready')"#,[ID])?;
        conn.execute("INSERT INTO attempts (run_id,attempt_id,task_id,action_id,role,harness,model,effort,status,exit_code,started_at)
            VALUES (?,1,1,1,'worker','claude','m','h','exited',3221225786,'ts')", [ID])?;
        conn.execute("INSERT INTO trace_events (run_id,actor,ev,event_json,claim_status,created_at)
            VALUES (?,'worker','writeAttempt',?,'active','ts')",(ID,r#"{"claim": "active", "ev": "writeAttempt", "from": "worker", "inAllowedPaths": false, "rev": 17, "taskId": 1}"#))?;
        drop(conn);
        let store = StateStore::open(&state, &[], DEFAULT_DB_FILENAME, false)?;
        assert_eq!(store.validate_run_isolation(ID, &[])?.owner_epoch, 7);
        assert!(store.settings(&store.get_run(ID)?)?.is_none());
        assert_eq!(store.list_attempts(ID)?[0].exit_code, Some(3_221_225_786));
        assert_eq!(store.get_task(ID, 1)?.allowed_paths, ["한글", "a.rs"]);
        assert_eq!(store.get_task(ID, 1)?.dod_commands, [["cargo", "test"]]);
        assert_eq!(
            export_runtime_trace(&store, ID, Some("existing"))?["events"][0]["rev"],
            17
        );
        assert!(store
            .validate_run_isolation(ID, &[tmp.path()])
            .unwrap_err()
            .is::<StatePathSecurityError>());
        let action = store
            .schedule_action(
                ID,
                7,
                1,
                ActionKind::WorkerTurn,
                None,
                Some(json!({"v":42})),
            )?
            .unwrap();
        let conn = Connection::open(&db)?;
        assert_eq!(
            conn.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0))?,
            "wal"
        );
        assert_eq!(
            conn.query_row(
                "SELECT status,kind,epoch FROM outbox_actions WHERE action_id=?",
                [action.action_id],
                |r| Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?
                ))
            )?,
            ("prepared".into(), "workerTurn".into(), 7)
        );
        conn.execute(
            "UPDATE runs SET worktree_path=? WHERE run_id=?",
            (tmp.path().to_str().unwrap(), ID),
        )?;
        assert!(store
            .validate_run_isolation(ID, &[])
            .unwrap_err()
            .is::<StatePathSecurityError>());
        Ok(())
    }
}
