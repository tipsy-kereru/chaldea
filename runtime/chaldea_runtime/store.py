"""SQLite WAL state store enforcing `formal/ChaldeaFormal/Runtime.lean` invariants.

Key guarantees:
1. State DB is refused if it resides inside the repository, linked git common dir, or worktree
   (worker-writable area), or if any user path component / SQLite sidecar is a symlink or
   Windows NTFS junction/reparse point.
2. Every state mutation runs in a `BEGIN IMMEDIATE` transaction.
3. Every manager mutation validates `epoch == runs.owner_epoch` (fencing stale owners).
4. Incoming deliveries record `processed_deliveries`, state mutations, optional next outbox
   action, and trace event in one atomic transaction BEFORE ACK can be sent.
5. Single-writer exclusion prevents launching a second writer while `active_writer_attempt_id`
   is occupied; tasks with `dispatchedUnknown` or `reconcileHold` actions cannot schedule new turns.
6. Rejected decisions transition tasks to `rejected` (NEVER `done`), so `complete_run` requires
   matching three-party evidence for EVERY task.
"""

from __future__ import annotations

import contextlib
import datetime as _dt
import json
import os
from pathlib import Path
import sqlite3
import stat
import subprocess
import sys
from typing import Any, Dict, List, Optional, Sequence, Tuple

from .models import (
    ActionKind,
    AttemptRecord,
    DecisionRecord,
    DeliveryOutcome,
    InvariantViolationError,
    OutboxRecord,
    OutboxStatus,
    RunRecord,
    RunStatus,
    StaleEpochError,
    StatePathSecurityError,
    TaskRecord,
    TaskSpec,
    TaskStatus,
)

MAX_REVIEW_ROUNDS = 3
MAX_CONSECUTIVE_FAILURES = 3
FILE_ATTRIBUTE_REPARSE_POINT = 0x0400
MACOS_SYSTEM_SYMLINKS = {Path("/var"), Path("/tmp"), Path("/etc")}


def utc_now() -> str:
    return _dt.datetime.now(_dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%fZ")


def default_state_dir() -> Path:
    """Return an OS user-scoped state directory outside any project worktree."""
    if os.name == "nt":
        base = os.environ.get("LOCALAPPDATA") or str(Path.home() / "AppData" / "Local")
        return Path(base) / "chaldea" / "state"
    xdg = os.environ.get("XDG_STATE_HOME")
    if xdg:
        return Path(xdg) / "chaldea"
    return Path.home() / ".local" / "state" / "chaldea"


def _is_subpath(candidate: Path, parent: Path) -> bool:
    try:
        candidate.relative_to(parent)
        return True
    except ValueError:
        return False


def _is_symlink_or_junction(path: Path) -> bool:
    """Detect POSIX symlinks and Windows symlinks / NTFS junctions (Python 3.9+)."""
    try:
        if path.is_symlink():
            return True
    except OSError:
        return False
    if os.name == "nt":
        isj = getattr(os.path, "isjunction", None)
        if isj is not None:
            try:
                if isj(str(path)):
                    return True
            except OSError:
                pass
        try:
            st = os.lstat(path)
            attrs = getattr(st, "st_file_attributes", 0)
            if attrs & FILE_ATTRIBUTE_REPARSE_POINT:
                return True
        except OSError:
            pass
    return False


def _has_unsafe_link_ancestor(path: Path) -> bool:
    """Reject symlinks and NTFS junctions along `path`, tolerating canonical macOS root links."""
    current = path
    while True:
        if _is_symlink_or_junction(current):
            if not (sys.platform == "darwin" and current in MACOS_SYSTEM_SYMLINKS):
                return True
        if current.parent == current:
            return False
        current = current.parent


def resolve_git_common_root(worktree: Path) -> Optional[Path]:
    """Return the main repository root containing `.git` for linked git worktrees."""
    try:
        proc = subprocess.run(
            ["git", "rev-parse", "--git-common-dir"],
            cwd=str(worktree),
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=10.0,
            shell=False,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired):
        return None
    if proc.returncode != 0:
        return None
    raw = proc.stdout.strip()
    if not raw:
        return None
    common_git = Path(raw)
    if not common_git.is_absolute():
        common_git = (worktree / common_git).resolve(strict=False)
    else:
        common_git = common_git.resolve(strict=False)
    return common_git.parent if common_git.name == ".git" else common_git


def validate_state_dir(
    state_dir: Path,
    forbidden_roots: Sequence[Path] = (),
) -> Path:
    """Validate that `state_dir` traverses no unsafe links and lies outside worker-writable roots."""
    expanded = Path(os.path.abspath(os.path.expanduser(str(state_dir))))
    if _has_unsafe_link_ancestor(expanded):
        raise StatePathSecurityError(f"State directory must not traverse symlinks or junctions: {expanded}")
    resolved = expanded.resolve(strict=False)
    expanded_roots: List[Path] = []
    for root in forbidden_roots:
        r = Path(os.path.abspath(os.path.expanduser(str(root)))).resolve(strict=False)
        expanded_roots.append(r)
        if r.is_dir():
            common = resolve_git_common_root(r)
            if common is not None:
                expanded_roots.append(common)
    for root_resolved in expanded_roots:
        if _is_subpath(resolved, root_resolved):
            raise StatePathSecurityError(
                f"State directory {resolved} must reside outside worker-writable root {root_resolved}"
            )
    return resolved


def _validate_db_filename(db_filename: str) -> str:
    if (
        not db_filename
        or "/" in db_filename
        or "\\" in db_filename
        or db_filename in (".", "..")
        or Path(db_filename).name != db_filename
    ):
        raise StatePathSecurityError(f"Invalid database filename: {db_filename!r}")
    return db_filename


class StateStore:
    """Transactional SQLite store for unattended Chaldea runs."""

    def __init__(
        self,
        state_dir: Path,
        forbidden_roots: Sequence[Path] = (),
        db_filename: str = "chaldea-runtime.sqlite3",
        create_if_missing: bool = True,
    ) -> None:
        safe_name = _validate_db_filename(db_filename)
        self.state_dir = validate_state_dir(state_dir, forbidden_roots=forbidden_roots)
        self.db_path = self.state_dir / safe_name
        self._check_db_and_sidecars_safe()

        if not create_if_missing:
            if not self.db_path.is_file():
                raise InvariantViolationError(f"State database does not exist: {self.db_path}")
            return

        self.state_dir.mkdir(parents=True, exist_ok=True)
        if os.name != "nt":
            try:
                os.chmod(self.state_dir, 0o700)
            except OSError:
                pass
        self._check_db_and_sidecars_safe()
        self._init_schema()
        if os.name != "nt" and self.db_path.exists():
            try:
                os.chmod(self.db_path, stat.S_IRUSR | stat.S_IWUSR)
            except OSError:
                pass

    def _check_db_and_sidecars_safe(self) -> None:
        for suffix in ("", "-wal", "-shm", "-journal"):
            candidate = Path(str(self.db_path) + suffix)
            if _is_symlink_or_junction(candidate):
                raise StatePathSecurityError(f"SQLite file must not be a symlink/junction: {candidate}")

    def validate_run_isolation(
        self,
        run_id: str,
        extra_forbidden_roots: Sequence[Path] = (),
    ) -> RunRecord:
        """Re-verify state DB lies outside the stored run's repo/worktree/git-common-dir."""
        run = self.get_run(run_id)
        roots = [Path(run.repo_root), Path(run.worktree_path), *extra_forbidden_roots]
        validate_state_dir(self.state_dir, forbidden_roots=roots)
        self._check_db_and_sidecars_safe()
        return run

    def _connect(self) -> sqlite3.Connection:
        self._check_db_and_sidecars_safe()
        conn = sqlite3.connect(str(self.db_path), timeout=30.0, isolation_level=None)
        conn.row_factory = sqlite3.Row
        conn.execute("PRAGMA foreign_keys = ON;")
        conn.execute("PRAGMA journal_mode = WAL;")
        conn.execute("PRAGMA synchronous = FULL;")
        return conn

    def _init_schema(self) -> None:
        schema_sql = (Path(__file__).resolve().parent / "schema.sql").read_text(encoding="utf-8")
        with contextlib.closing(self._connect()) as conn:
            conn.executescript(schema_sql)

    def _begin(self, conn: sqlite3.Connection) -> None:
        conn.execute("BEGIN IMMEDIATE;")

    def _require_run(self, conn: sqlite3.Connection, run_id: str) -> sqlite3.Row:
        row = conn.execute("SELECT * FROM runs WHERE run_id = ?", (run_id,)).fetchone()
        if row is None:
            raise InvariantViolationError(f"Unknown run_id: {run_id}")
        return row

    def _require_epoch(self, run_row: sqlite3.Row, epoch: int) -> None:
        if int(run_row["owner_epoch"]) != epoch:
            raise StaleEpochError(
                f"Stale epoch {epoch} for run {run_row['run_id']} (current epoch {run_row['owner_epoch']})"
            )

    def _record_trace(
        self,
        conn: sqlite3.Connection,
        run_id: str,
        actor: str,
        ev: str,
        fields: Dict[str, Any],
        claim_status: str,
    ) -> None:
        payload = {"from": actor, "ev": ev, **fields, "claim": claim_status}
        conn.execute(
            """
            INSERT INTO trace_events (run_id, actor, ev, event_json, claim_status, created_at)
            VALUES (?, ?, ?, ?, ?, ?)
            """,
            (run_id, actor, ev, json.dumps(payload, sort_keys=True), claim_status, utc_now()),
        )

    def _row_to_run(self, row: sqlite3.Row) -> RunRecord:
        return RunRecord(
            run_id=row["run_id"],
            repo_root=row["repo_root"],
            worktree_path=row["worktree_path"],
            base_rev=row["base_rev"],
            budget_max_turns=int(row["budget_max_turns"]),
            budget_max_usd=float(row["budget_max_usd"]),
            turns_used=int(row["turns_used"]),
            cost_usd=float(row["cost_usd"]),
            status=RunStatus(row["status"]),
            owner_epoch=int(row["owner_epoch"]),
            owner_id=row["owner_id"],
            lease_heartbeat_at=row["lease_heartbeat_at"],
            active_writer_attempt_id=(
                int(row["active_writer_attempt_id"])
                if row["active_writer_attempt_id"] is not None
                else None
            ),
            active_writer_task_id=(
                int(row["active_writer_task_id"])
                if row["active_writer_task_id"] is not None
                else None
            ),
            completions=int(row["completions"]),
            orca_attached=bool(row["orca_attached"]),
            created_at=row["created_at"],
            updated_at=row["updated_at"],
        )

    def _row_to_task(self, row: sqlite3.Row) -> TaskRecord:
        return TaskRecord(
            run_id=row["run_id"],
            task_id=int(row["task_id"]),
            title=row["title"],
            spec=row["spec"],
            allowed_paths=json.loads(row["allowed_paths_json"]),
            dod_commands=json.loads(row["dod_commands_json"]),
            depends_on=json.loads(row["depends_on_json"]),
            status=TaskStatus(row["status"]),
            review_round=int(row["review_round"]),
            consecutive_failures=int(row["consecutive_failures"]),
            last_failure_sig=row["last_failure_sig"],
            reported_rev=row["reported_rev"],
            verified_rev=row["verified_rev"],
            pass_rev=row["pass_rev"],
            worker_fallback_active=bool(row["worker_fallback_active"]),
            reviewer_fallback_active=bool(row["reviewer_fallback_active"]),
            pre_block_status=row["pre_block_status"],
        )

    def _row_to_outbox(self, row: sqlite3.Row) -> OutboxRecord:
        return OutboxRecord(
            run_id=row["run_id"],
            action_id=int(row["action_id"]),
            task_id=int(row["task_id"]),
            kind=ActionKind(row["kind"]),
            epoch=int(row["epoch"]),
            status=OutboxStatus(row["status"]),
            payload=json.loads(row["payload_json"]),
            attempt_id=int(row["attempt_id"]) if row["attempt_id"] is not None else None,
            external_session_id=row["external_session_id"],
            created_at=row["created_at"],
            updated_at=row["updated_at"],
        )

    def _row_to_attempt(self, row: sqlite3.Row) -> AttemptRecord:
        return AttemptRecord(
            run_id=row["run_id"],
            attempt_id=int(row["attempt_id"]),
            task_id=int(row["task_id"]),
            action_id=int(row["action_id"]),
            role=row["role"],
            harness=row["harness"],
            model=row["model"],
            effort=row["effort"],
            session_id=row["session_id"],
            pid=int(row["pid"]) if row["pid"] is not None else None,
            pid_start_time=row["pid_start_time"],
            status=row["status"],
            exit_code=int(row["exit_code"]) if row["exit_code"] is not None else None,
            outcome=row["outcome"],
            report_path=row["report_path"],
            started_at=row["started_at"],
            ended_at=row["ended_at"],
        )

    def _row_to_decision(self, row: sqlite3.Row) -> DecisionRecord:
        return DecisionRecord(
            decision_id=int(row["decision_id"]),
            run_id=row["run_id"],
            task_id=int(row["task_id"]),
            status=row["status"],
            role=row["role"],
            requested_permission=row["requested_permission"],
            target=row["target"],
            reason=row["reason"],
            resolution_note=row["resolution_note"],
            created_at=row["created_at"],
            resolved_at=row["resolved_at"],
        )

    # ------------------------------------------------------------------
    # Run lifecycle & reads
    # ------------------------------------------------------------------

    def create_run(
        self,
        run_id: str,
        repo_root: Path,
        worktree_path: Path,
        base_rev: str,
        tasks: Sequence[TaskSpec],
        budget_max_turns: int,
        budget_max_usd: float,
        owner_id: str,
    ) -> RunRecord:
        if not tasks:
            raise InvariantViolationError("At least one task is required to create a run")
        if budget_max_turns < 0 or budget_max_usd < 0:
            raise InvariantViolationError("Budget limits must be non-negative")
        validate_state_dir(self.state_dir, forbidden_roots=(repo_root, worktree_path))
        now = utc_now()
        conn = self._connect()
        try:
            self._begin(conn)
            conn.execute(
                """
                INSERT INTO runs (
                    run_id, repo_root, worktree_path, base_rev,
                    budget_max_turns, budget_max_usd, turns_used, cost_usd,
                    status, owner_epoch, owner_id, lease_heartbeat_at,
                    active_writer_attempt_id, active_writer_task_id,
                    completions, orca_attached, created_at, updated_at
                ) VALUES (?, ?, ?, ?, ?, ?, 0, 0.0, 'active', 1, ?, ?, NULL, NULL, 0, 0, ?, ?)
                """,
                (
                    run_id,
                    str(Path(repo_root).resolve()),
                    str(Path(worktree_path).resolve()),
                    base_rev,
                    budget_max_turns,
                    float(budget_max_usd),
                    owner_id,
                    now,
                    now,
                    now,
                ),
            )
            for t in tasks:
                conn.execute(
                    """
                    INSERT INTO tasks (
                        run_id, task_id, title, spec, allowed_paths_json,
                        dod_commands_json, depends_on_json, status
                    ) VALUES (?, ?, ?, ?, ?, ?, ?, 'ready')
                    """,
                    (
                        run_id,
                        t.task_id,
                        t.title,
                        t.spec,
                        json.dumps(list(t.allowed_paths)),
                        json.dumps([list(c) for c in t.dod_commands]),
                        json.dumps(list(t.depends_on)),
                    ),
                )
            conn.execute("COMMIT;")
            return self._row_to_run(self._require_run(conn, run_id))
        except Exception:
            conn.execute("ROLLBACK;")
            raise
        finally:
            conn.close()

    def get_run(self, run_id: str) -> RunRecord:
        with contextlib.closing(self._connect()) as conn:
            return self._row_to_run(self._require_run(conn, run_id))

    def list_runs(self) -> List[RunRecord]:
        with contextlib.closing(self._connect()) as conn:
            rows = conn.execute("SELECT * FROM runs ORDER BY created_at DESC").fetchall()
            return [self._row_to_run(r) for r in rows]

    def list_tasks(self, run_id: str) -> List[TaskRecord]:
        with contextlib.closing(self._connect()) as conn:
            rows = conn.execute(
                "SELECT * FROM tasks WHERE run_id = ? ORDER BY task_id ASC",
                (run_id,),
            ).fetchall()
            return [self._row_to_task(r) for r in rows]

    def get_task(self, run_id: str, task_id: int) -> TaskRecord:
        with contextlib.closing(self._connect()) as conn:
            row = conn.execute(
                "SELECT * FROM tasks WHERE run_id = ? AND task_id = ?",
                (run_id, task_id),
            ).fetchone()
            if row is None:
                raise InvariantViolationError(f"Unknown task {task_id} in run {run_id}")
            return self._row_to_task(row)

    def list_outbox(self, run_id: str) -> List[OutboxRecord]:
        with contextlib.closing(self._connect()) as conn:
            rows = conn.execute(
                "SELECT * FROM outbox_actions WHERE run_id = ? ORDER BY action_id ASC",
                (run_id,),
            ).fetchall()
            return [self._row_to_outbox(r) for r in rows]

    def list_attempts(self, run_id: str) -> List[AttemptRecord]:
        with contextlib.closing(self._connect()) as conn:
            rows = conn.execute(
                "SELECT * FROM attempts WHERE run_id = ? ORDER BY attempt_id ASC",
                (run_id,),
            ).fetchall()
            return [self._row_to_attempt(r) for r in rows]

    def list_decisions(self, run_id: str, open_only: bool = False) -> List[DecisionRecord]:
        sql = "SELECT * FROM decisions WHERE run_id = ?"
        params: List[Any] = [run_id]
        if open_only:
            sql += " AND status = 'open'"
        sql += " ORDER BY decision_id ASC"
        with contextlib.closing(self._connect()) as conn:
            rows = conn.execute(sql, params).fetchall()
            return [self._row_to_decision(r) for r in rows]

    def next_delivery_id(self, run_id: str) -> int:
        """O(1) monotonically increasing delivery ID from `processed_deliveries`."""
        with contextlib.closing(self._connect()) as conn:
            row = conn.execute(
                "SELECT COALESCE(MAX(delivery_id), 0) AS max_id FROM processed_deliveries WHERE run_id = ?",
                (run_id,),
            ).fetchone()
            return int(row["max_id"]) + 1

    # ------------------------------------------------------------------
    # Lease fencing & heartbeat
    # ------------------------------------------------------------------

    def restart_manager(self, run_id: str, new_owner_id: str) -> RunRecord:
        now = utc_now()
        conn = self._connect()
        try:
            self._begin(conn)
            row = self._require_run(conn, run_id)
            next_epoch = int(row["owner_epoch"]) + 1
            conn.execute(
                """
                UPDATE runs
                SET owner_epoch = ?, owner_id = ?, lease_heartbeat_at = ?, updated_at = ?
                WHERE run_id = ?
                """,
                (next_epoch, new_owner_id, now, now, run_id),
            )
            self._record_trace(conn, run_id, "manager", "managerRestart", {}, row["status"])
            conn.execute("COMMIT;")
            return self._row_to_run(self._require_run(conn, run_id))
        except Exception:
            conn.execute("ROLLBACK;")
            raise
        finally:
            conn.close()

    def heartbeat(self, run_id: str, epoch: int) -> None:
        now = utc_now()
        conn = self._connect()
        try:
            self._begin(conn)
            row = self._require_run(conn, run_id)
            self._require_epoch(row, epoch)
            conn.execute(
                "UPDATE runs SET lease_heartbeat_at = ?, updated_at = ? WHERE run_id = ?",
                (now, now, run_id),
            )
            conn.execute("COMMIT;")
        except Exception:
            conn.execute("ROLLBACK;")
            raise
        finally:
            conn.close()

    # ------------------------------------------------------------------
    # Outbox scheduling, dispatch, reconciliation
    # ------------------------------------------------------------------

    def _task_ready_for_kind(self, status: str, kind: ActionKind) -> bool:
        if kind == ActionKind.WORKER_TURN:
            return status == TaskStatus.READY.value
        if kind == ActionKind.REVIEWER_TURN:
            return status == TaskStatus.VERIFIED.value
        return status not in (
            TaskStatus.DONE.value,
            TaskStatus.REJECTED.value,
            TaskStatus.BLOCKED_DECISION.value,
        )

    def _task_has_held_action(self, conn: sqlite3.Connection, run_id: str, task_id: int) -> bool:
        row = conn.execute(
            """
            SELECT 1 FROM outbox_actions
            WHERE run_id = ? AND task_id = ? AND status IN ('dispatchedUnknown', 'reconcileHold')
            LIMIT 1
            """,
            (run_id, task_id),
        ).fetchone()
        return row is not None

    def _next_action_id(self, conn: sqlite3.Connection, run_id: str) -> int:
        row = conn.execute(
            "SELECT COALESCE(MAX(action_id), 0) AS max_id FROM outbox_actions WHERE run_id = ?",
            (run_id,),
        ).fetchone()
        return int(row["max_id"]) + 1

    def _next_attempt_id(self, conn: sqlite3.Connection, run_id: str) -> int:
        row = conn.execute(
            "SELECT COALESCE(MAX(attempt_id), 0) AS max_id FROM attempts WHERE run_id = ?",
            (run_id,),
        ).fetchone()
        return int(row["max_id"]) + 1

    def _try_enqueue_in_tx(
        self,
        conn: sqlite3.Connection,
        run_row: sqlite3.Row,
        task_id: int,
        kind: ActionKind,
        action_id: Optional[int] = None,
        payload: Optional[Dict[str, Any]] = None,
        record_trace_event: bool = True,
    ) -> Optional[OutboxRecord]:
        run_id = run_row["run_id"]
        if run_row["status"] != RunStatus.ACTIVE.value:
            return None
        aid = action_id if action_id is not None else self._next_action_id(conn, run_id)
        dup = conn.execute(
            "SELECT 1 FROM outbox_actions WHERE run_id = ? AND action_id = ?",
            (run_id, aid),
        ).fetchone()
        if dup is not None:
            return None
        if self._task_has_held_action(conn, run_id, task_id):
            return None

        turns_used = int(run_row["turns_used"])
        budget_max = int(run_row["budget_max_turns"])
        cost_usd = float(run_row["cost_usd"])
        budget_usd = float(run_row["budget_max_usd"])
        epoch = int(run_row["owner_epoch"])

        if turns_used >= budget_max or (budget_usd > 0 and cost_usd >= budget_usd):
            now = utc_now()
            conn.execute(
                "UPDATE runs SET status = 'budgetExhausted', updated_at = ? WHERE run_id = ?",
                (now, run_id),
            )
            if record_trace_event and turns_used >= budget_max:
                # Matches Runtime.lean's `tryEnqueue` flipping `runStatus := .budgetExhausted`.
                self._record_trace(
                    conn,
                    run_id,
                    "manager",
                    "scheduleAction",
                    {"epoch": epoch, "actionId": aid, "taskId": task_id, "kind": kind.value},
                    RunStatus.BUDGET_EXHAUSTED.value,
                )
            return None

        task_row = conn.execute(
            "SELECT * FROM tasks WHERE run_id = ? AND task_id = ?",
            (run_id, task_id),
        ).fetchone()
        if task_row is None or not self._task_ready_for_kind(task_row["status"], kind):
            return None

        now = utc_now()
        next_turns = turns_used + 1
        next_status = (
            RunStatus.BUDGET_EXHAUSTED.value
            if next_turns >= budget_max
            else RunStatus.ACTIVE.value
        )
        conn.execute(
            """
            INSERT INTO outbox_actions (
                run_id, action_id, task_id, kind, epoch, status, payload_json,
                attempt_id, external_session_id, created_at, updated_at
            ) VALUES (?, ?, ?, ?, ?, 'prepared', ?, NULL, NULL, ?, ?)
            """,
            (run_id, aid, task_id, kind.value, epoch, json.dumps(payload or {}), now, now),
        )
        conn.execute(
            "UPDATE runs SET turns_used = ?, status = ?, updated_at = ? WHERE run_id = ?",
            (next_turns, next_status, now, run_id),
        )
        if record_trace_event:
            self._record_trace(
                conn,
                run_id,
                "manager",
                "scheduleAction",
                {"epoch": epoch, "actionId": aid, "taskId": task_id, "kind": kind.value},
                next_status,
            )
        row = conn.execute(
            "SELECT * FROM outbox_actions WHERE run_id = ? AND action_id = ?",
            (run_id, aid),
        ).fetchone()
        return self._row_to_outbox(row)

    def schedule_action(
        self,
        run_id: str,
        epoch: int,
        task_id: int,
        kind: ActionKind,
        action_id: Optional[int] = None,
        payload: Optional[Dict[str, Any]] = None,
    ) -> Optional[OutboxRecord]:
        conn = self._connect()
        try:
            self._begin(conn)
            run_row = self._require_run(conn, run_id)
            self._require_epoch(run_row, epoch)
            rec = self._try_enqueue_in_tx(
                conn,
                run_row,
                task_id=task_id,
                kind=kind,
                action_id=action_id,
                payload=payload,
                record_trace_event=True,
            )
            conn.execute("COMMIT;")
            return rec
        except Exception:
            conn.execute("ROLLBACK;")
            raise
        finally:
            conn.close()

    def dispatch_action(
        self,
        run_id: str,
        epoch: int,
        action_id: int,
        role: str,
        harness: str,
        model: str,
        effort: str,
        report_path: Optional[str] = None,
    ) -> Tuple[OutboxRecord, AttemptRecord]:
        """Transition a `prepared` action to `dispatchedUnknown` BEFORE spawning external work."""
        now = utc_now()
        conn = self._connect()
        try:
            self._begin(conn)
            run_row = self._require_run(conn, run_id)
            self._require_epoch(run_row, epoch)
            if run_row["status"] not in (RunStatus.ACTIVE.value, RunStatus.BUDGET_EXHAUSTED.value):
                raise InvariantViolationError(
                    f"Cannot dispatch in run status {run_row['status']}"
                )
            act = conn.execute(
                "SELECT * FROM outbox_actions WHERE run_id = ? AND action_id = ?",
                (run_id, action_id),
            ).fetchone()
            if act is None:
                raise InvariantViolationError(f"Unknown action_id {action_id}")
            if act["status"] != OutboxStatus.PREPARED.value:
                raise InvariantViolationError(
                    f"Action {action_id} is {act['status']}, not prepared (blind re-dispatch forbidden)"
                )
            task_id = int(act["task_id"])
            kind = ActionKind(act["kind"])
            attempt_id = self._next_attempt_id(conn, run_id)

            if kind == ActionKind.WORKER_TURN:
                if run_row["active_writer_attempt_id"] is not None:
                    raise InvariantViolationError(
                        f"Single-writer lock held by attempt {run_row['active_writer_attempt_id']}"
                    )
                task_row = conn.execute(
                    "SELECT * FROM tasks WHERE run_id = ? AND task_id = ?",
                    (run_id, task_id),
                ).fetchone()
                if task_row is None or task_row["status"] != TaskStatus.READY.value:
                    raise InvariantViolationError(
                        f"Task {task_id} is not ready for worker dispatch"
                    )
                conn.execute(
                    """
                    UPDATE runs
                    SET active_writer_attempt_id = ?, active_writer_task_id = ?, updated_at = ?
                    WHERE run_id = ?
                    """,
                    (attempt_id, task_id, now, run_id),
                )
                conn.execute(
                    "UPDATE tasks SET status = 'running' WHERE run_id = ? AND task_id = ?",
                    (run_id, task_id),
                )
            elif kind == ActionKind.REVIEWER_TURN:
                if run_row["active_writer_attempt_id"] is not None:
                    raise InvariantViolationError(
                        f"Cannot dispatch reviewer while writer attempt {run_row['active_writer_attempt_id']} is active"
                    )
                task_row = conn.execute(
                    "SELECT * FROM tasks WHERE run_id = ? AND task_id = ?",
                    (run_id, task_id),
                ).fetchone()
                if task_row is None or task_row["status"] != TaskStatus.VERIFIED.value:
                    raise InvariantViolationError(
                        f"Task {task_id} must be verified before reviewer dispatch (got {task_row['status'] if task_row else None})"
                    )

            conn.execute(
                """
                INSERT INTO attempts (
                    run_id, attempt_id, task_id, action_id, role, harness, model, effort,
                    session_id, pid, pid_start_time, status, exit_code, outcome, report_path,
                    started_at, ended_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, NULL, NULL, NULL, 'dispatched', NULL, NULL, ?, ?, NULL)
                """,
                (run_id, attempt_id, task_id, action_id, role, harness, model, effort, report_path, now),
            )
            conn.execute(
                """
                UPDATE outbox_actions
                SET status = 'dispatchedUnknown', attempt_id = ?, updated_at = ?
                WHERE run_id = ? AND action_id = ?
                """,
                (attempt_id, now, run_id, action_id),
            )
            self._record_trace(
                conn,
                run_id,
                "manager",
                "dispatchAction",
                {"epoch": epoch, "actionId": action_id, "attempt": attempt_id},
                run_row["status"],
            )
            conn.execute("COMMIT;")
            act_row = conn.execute(
                "SELECT * FROM outbox_actions WHERE run_id = ? AND action_id = ?",
                (run_id, action_id),
            ).fetchone()
            att_row = conn.execute(
                "SELECT * FROM attempts WHERE run_id = ? AND attempt_id = ?",
                (run_id, attempt_id),
            ).fetchone()
            return self._row_to_outbox(act_row), self._row_to_attempt(att_row)
        except Exception:
            conn.execute("ROLLBACK;")
            raise
        finally:
            conn.close()

    def record_attempt_process(
        self,
        run_id: str,
        epoch: int,
        attempt_id: int,
        pid: Optional[int] = None,
        pid_start_time: Optional[str] = None,
        session_id: Optional[str] = None,
    ) -> None:
        conn = self._connect()
        try:
            self._begin(conn)
            run_row = self._require_run(conn, run_id)
            self._require_epoch(run_row, epoch)
            conn.execute(
                """
                UPDATE attempts
                SET pid = COALESCE(?, pid),
                    pid_start_time = COALESCE(?, pid_start_time),
                    session_id = COALESCE(?, session_id)
                WHERE run_id = ? AND attempt_id = ?
                """,
                (pid, pid_start_time, session_id, run_id, attempt_id),
            )
            if session_id is not None:
                conn.execute(
                    """
                    UPDATE outbox_actions
                    SET external_session_id = ?, updated_at = ?
                    WHERE run_id = ? AND attempt_id = ?
                    """,
                    (session_id, utc_now(), run_id, attempt_id),
                )
            conn.execute("COMMIT;")
        except Exception:
            conn.execute("ROLLBACK;")
            raise
        finally:
            conn.close()

    def reconcile_action(
        self,
        run_id: str,
        epoch: int,
        action_id: int,
        outcome: Optional[bool],
        cost_delta_usd: float = 0.0,
    ) -> OutboxRecord:
        now = utc_now()
        conn = self._connect()
        try:
            self._begin(conn)
            run_row = self._require_run(conn, run_id)
            self._require_epoch(run_row, epoch)
            act = conn.execute(
                "SELECT * FROM outbox_actions WHERE run_id = ? AND action_id = ?",
                (run_id, action_id),
            ).fetchone()
            if act is None:
                raise InvariantViolationError(f"Unknown action_id {action_id}")
            if act["status"] != OutboxStatus.DISPATCHED_UNKNOWN.value:
                raise InvariantViolationError(
                    f"Cannot reconcile action {action_id} in state {act['status']}"
                )
            if outcome is True:
                next_st = OutboxStatus.CONFIRMED.value
            elif outcome is False:
                next_st = OutboxStatus.FAILED.value
            else:
                next_st = OutboxStatus.RECONCILE_HOLD.value
            conn.execute(
                "UPDATE outbox_actions SET status = ?, updated_at = ? WHERE run_id = ? AND action_id = ?",
                (next_st, now, run_id, action_id),
            )
            cost_exhausted = False
            if cost_delta_usd > 0:
                new_cost = float(run_row["cost_usd"]) + float(cost_delta_usd)
                budget_usd = float(run_row["budget_max_usd"])
                new_status = run_row["status"]
                if budget_usd > 0 and new_cost >= budget_usd and new_status == RunStatus.ACTIVE.value:
                    new_status = RunStatus.BUDGET_EXHAUSTED.value
                    cost_exhausted = True
                conn.execute(
                    "UPDATE runs SET cost_usd = ?, status = ?, updated_at = ? WHERE run_id = ?",
                    (new_cost, new_status, now, run_id),
                )
                run_row = self._require_run(conn, run_id)
            self._record_trace(
                conn,
                run_id,
                "manager",
                "reconcileAction",
                {
                    "epoch": epoch,
                    "actionId": action_id,
                    "outcome": outcome,
                    "costExhausted": cost_exhausted,
                },
                run_row["status"],
            )
            conn.execute("COMMIT;")
            row = conn.execute(
                "SELECT * FROM outbox_actions WHERE run_id = ? AND action_id = ?",
                (run_id, action_id),
            ).fetchone()
            return self._row_to_outbox(row)
        except Exception:
            conn.execute("ROLLBACK;")
            raise
        finally:
            conn.close()

    # ------------------------------------------------------------------
    # Atomic receive-record + next-action schedule before ACK
    # ------------------------------------------------------------------

    def receive_delivery_and_schedule(
        self,
        run_id: str,
        epoch: int,
        delivery_id: int,
        task_id: int,
        outcome: DeliveryOutcome,
        *,
        attempt_id: Optional[int] = None,
        rev: Optional[str] = None,
        reported: bool = False,
        exit_code: Optional[int] = None,
        role: str = "worker",
        activate_fallback: bool = True,
        permission_request: Optional[Dict[str, str]] = None,
        next_action: Optional[Tuple[Optional[int], ActionKind, Optional[Dict[str, Any]]]] = None,
    ) -> Tuple[bool, Optional[OutboxRecord]]:
        now = utc_now()
        conn = self._connect()
        try:
            self._begin(conn)
            run_row = self._require_run(conn, run_id)
            self._require_epoch(run_row, epoch)

            existing = conn.execute(
                "SELECT 1 FROM processed_deliveries WHERE run_id = ? AND delivery_id = ?",
                (run_id, delivery_id),
            ).fetchone()
            if existing is not None:
                conn.execute("COMMIT;")
                return False, None

            conn.execute(
                """
                INSERT INTO processed_deliveries (run_id, delivery_id, acked, received_at, acked_at)
                VALUES (?, ?, 0, ?, NULL)
                """,
                (run_id, delivery_id, now),
            )

            task_row = conn.execute(
                "SELECT * FROM tasks WHERE run_id = ? AND task_id = ?",
                (run_id, task_id),
            ).fetchone()
            if task_row is None:
                raise InvariantViolationError(f"Unknown task {task_id} in run {run_id}")

            trace_fields: Dict[str, Any] = {
                "epoch": epoch,
                "deliveryId": delivery_id,
                "taskId": task_id,
                "payload": outcome.value,
            }

            if outcome == DeliveryOutcome.WORKER_EXITED:
                if attempt_id is None or rev is None:
                    raise InvariantViolationError("workerExited requires attempt_id and rev")
                if (
                    run_row["active_writer_attempt_id"] == attempt_id
                    and run_row["active_writer_task_id"] == task_id
                ):
                    conn.execute(
                        """
                        UPDATE runs
                        SET active_writer_attempt_id = NULL, active_writer_task_id = NULL, updated_at = ?
                        WHERE run_id = ?
                        """,
                        (now, run_id),
                    )
                if task_row["status"] == TaskStatus.RUNNING.value:
                    # Clear stale reported_rev when reported=False (R1-06).
                    new_reported = rev if reported else None
                    conn.execute(
                        "UPDATE tasks SET status = 'ready', reported_rev = ? WHERE run_id = ? AND task_id = ?",
                        (new_reported, run_id, task_id),
                    )
                conn.execute(
                    """
                    UPDATE attempts
                    SET status = 'exited', exit_code = ?, outcome = ?, ended_at = ?
                    WHERE run_id = ? AND attempt_id = ?
                    """,
                    (exit_code, "succeeded" if reported else "exited_no_report", now, run_id, attempt_id),
                )
                trace_fields.update({"attempt": attempt_id, "rev": rev, "reported": bool(reported)})

            elif outcome == DeliveryOutcome.DISK_VERIFIED:
                if rev is None:
                    raise InvariantViolationError("diskVerified requires rev")
                if (
                    task_row["status"] == TaskStatus.READY.value
                    and run_row["active_writer_attempt_id"] is None
                ):
                    conn.execute(
                        """
                        UPDATE tasks
                        SET status = 'verified', verified_rev = ?, consecutive_failures = 0, last_failure_sig = NULL
                        WHERE run_id = ? AND task_id = ?
                        """,
                        (rev, run_id, task_id),
                    )
                trace_fields["rev"] = rev

            elif outcome == DeliveryOutcome.REVIEWER_PASS:
                if rev is None:
                    raise InvariantViolationError("reviewerPass requires rev")
                if (
                    task_row["status"] == TaskStatus.VERIFIED.value
                    and task_row["verified_rev"] == rev
                ):
                    next_round = min(int(task_row["review_round"]) + 1, MAX_REVIEW_ROUNDS)
                    conn.execute(
                        "UPDATE tasks SET pass_rev = ?, review_round = ? WHERE run_id = ? AND task_id = ?",
                        (rev, next_round, run_id, task_id),
                    )
                if attempt_id is not None:
                    conn.execute(
                        """
                        UPDATE attempts
                        SET status = 'exited', exit_code = ?, outcome = 'pass', ended_at = ?
                        WHERE run_id = ? AND attempt_id = ?
                        """,
                        (exit_code if exit_code is not None else 0, now, run_id, attempt_id),
                    )
                trace_fields["rev"] = rev

            elif outcome == DeliveryOutcome.PERMISSION_DENIED:
                if attempt_id is None:
                    raise InvariantViolationError("permissionDenied requires attempt_id")
                if (
                    run_row["active_writer_attempt_id"] == attempt_id
                    and run_row["active_writer_task_id"] == task_id
                ):
                    conn.execute(
                        """
                        UPDATE runs
                        SET active_writer_attempt_id = NULL, active_writer_task_id = NULL, updated_at = ?
                        WHERE run_id = ?
                        """,
                        (now, run_id),
                    )
                if task_row["status"] not in (TaskStatus.DONE.value, TaskStatus.REJECTED.value):
                    pre_status = (
                        task_row["pre_block_status"]
                        if task_row["status"] == TaskStatus.BLOCKED_DECISION.value
                        else task_row["status"]
                    )
                    conn.execute(
                        """
                        UPDATE tasks
                        SET status = 'blockedDecision', pre_block_status = ?
                        WHERE run_id = ? AND task_id = ?
                        """,
                        (pre_status, run_id, task_id),
                    )
                req = permission_request or {}
                open_dec = conn.execute(
                    "SELECT decision_id FROM decisions WHERE run_id = ? AND task_id = ? AND status = 'open'",
                    (run_id, task_id),
                ).fetchone()
                if open_dec is None:
                    conn.execute(
                        """
                        INSERT INTO decisions (
                            run_id, task_id, status, role, requested_permission,
                            target, reason, resolution_note, created_at, resolved_at
                        ) VALUES (?, ?, 'open', ?, ?, ?, ?, NULL, ?, NULL)
                        """,
                        (
                            run_id,
                            task_id,
                            req.get("role", role),
                            req.get("requested_permission", "unspecified"),
                            req.get("target", ""),
                            req.get("reason", "Permission denied under unattended role policy"),
                            now,
                        ),
                    )
                if attempt_id > 0:
                    conn.execute(
                        """
                        UPDATE attempts
                        SET status = 'exited', exit_code = ?, outcome = 'permission_denied', ended_at = ?
                        WHERE run_id = ? AND attempt_id = ?
                        """,
                        (exit_code, now, run_id, attempt_id),
                    )
                trace_fields["attempt"] = attempt_id

            elif outcome == DeliveryOutcome.RATE_LIMITED:
                if attempt_id is None:
                    raise InvariantViolationError("rateLimited requires attempt_id")
                if (
                    run_row["active_writer_attempt_id"] == attempt_id
                    and run_row["active_writer_task_id"] == task_id
                ):
                    conn.execute(
                        """
                        UPDATE runs
                        SET active_writer_attempt_id = NULL, active_writer_task_id = NULL, updated_at = ?
                        WHERE run_id = ?
                        """,
                        (now, run_id),
                    )
                # Separate per-role fallback flags (R1-04 / R2-02): activate only when switching to fallback.
                if role == "reviewer":
                    if activate_fallback:
                        conn.execute(
                            "UPDATE tasks SET reviewer_fallback_active = 1 WHERE run_id = ? AND task_id = ?",
                            (run_id, task_id),
                        )
                else:
                    if task_row["status"] == TaskStatus.RUNNING.value:
                        if activate_fallback:
                            conn.execute(
                                "UPDATE tasks SET status = 'ready', worker_fallback_active = 1 WHERE run_id = ? AND task_id = ?",
                                (run_id, task_id),
                            )
                        else:
                            conn.execute(
                                "UPDATE tasks SET status = 'ready' WHERE run_id = ? AND task_id = ?",
                                (run_id, task_id),
                            )
                    elif activate_fallback:
                        conn.execute(
                            "UPDATE tasks SET worker_fallback_active = 1 WHERE run_id = ? AND task_id = ?",
                            (run_id, task_id),
                        )
                if attempt_id > 0:
                    conn.execute(
                        """
                        UPDATE attempts
                        SET status = 'exited', exit_code = ?, outcome = 'rate_limit', ended_at = ?
                        WHERE run_id = ? AND attempt_id = ?
                        """,
                        (exit_code, now, run_id, attempt_id),
                    )
                trace_fields["attempt"] = attempt_id

            scheduled: Optional[OutboxRecord] = None
            run_row = self._require_run(conn, run_id)
            if next_action is not None:
                na_id, na_kind, na_payload = next_action
                scheduled = self._try_enqueue_in_tx(
                    conn,
                    run_row,
                    task_id=task_id,
                    kind=na_kind,
                    action_id=na_id,
                    payload=na_payload,
                    record_trace_event=False,
                )
                if scheduled is not None:
                    trace_fields["nextActionId"] = scheduled.action_id
                    trace_fields["nextKind"] = scheduled.kind.value
                run_row = self._require_run(conn, run_id)

            self._record_trace(
                conn,
                run_id,
                "manager",
                "receiveDelivery",
                trace_fields,
                run_row["status"],
            )
            conn.execute("COMMIT;")
            return True, scheduled
        except Exception:
            conn.execute("ROLLBACK;")
            raise
        finally:
            conn.close()

    def mark_delivery_acked(self, run_id: str, epoch: int, delivery_id: int) -> None:
        now = utc_now()
        conn = self._connect()
        try:
            self._begin(conn)
            run_row = self._require_run(conn, run_id)
            self._require_epoch(run_row, epoch)
            row = conn.execute(
                "SELECT acked FROM processed_deliveries WHERE run_id = ? AND delivery_id = ?",
                (run_id, delivery_id),
            ).fetchone()
            if row is None:
                raise InvariantViolationError(
                    f"Cannot ACK delivery {delivery_id} before it is persisted"
                )
            if int(row["acked"]) == 0:
                conn.execute(
                    """
                    UPDATE processed_deliveries
                    SET acked = 1, acked_at = ?
                    WHERE run_id = ? AND delivery_id = ?
                    """,
                    (now, run_id, delivery_id),
                )
                self._record_trace(
                    conn,
                    run_id,
                    "manager",
                    "sendAck",
                    {"epoch": epoch, "deliveryId": delivery_id},
                    run_row["status"],
                )
            conn.execute("COMMIT;")
        except Exception:
            conn.execute("ROLLBACK;")
            raise
        finally:
            conn.close()

    def record_check_failure(
        self,
        run_id: str,
        epoch: int,
        task_id: int,
        failure_sig: str,
    ) -> Tuple[int, bool]:
        now = utc_now()
        conn = self._connect()
        try:
            self._begin(conn)
            run_row = self._require_run(conn, run_id)
            self._require_epoch(run_row, epoch)
            task_row = conn.execute(
                "SELECT * FROM tasks WHERE run_id = ? AND task_id = ?",
                (run_id, task_id),
            ).fetchone()
            if task_row is None:
                raise InvariantViolationError(f"Unknown task {task_id}")
            if task_row["status"] in (TaskStatus.DONE.value, TaskStatus.REJECTED.value):
                raise InvariantViolationError(f"Cannot record check failure on terminal task {task_id}")
            if task_row["last_failure_sig"] == failure_sig:
                count = int(task_row["consecutive_failures"]) + 1
            else:
                count = 1
            escalated = count >= MAX_CONSECUTIVE_FAILURES
            conn.execute(
                """
                UPDATE tasks
                SET consecutive_failures = ?, last_failure_sig = ?,
                    status = ?, verified_rev = NULL, pass_rev = NULL,
                    pre_block_status = ?
                WHERE run_id = ? AND task_id = ?
                """,
                (
                    count,
                    failure_sig,
                    TaskStatus.BLOCKED_DECISION.value if escalated else TaskStatus.READY.value,
                    TaskStatus.READY.value if escalated else None,
                    run_id,
                    task_id,
                ),
            )
            if escalated:
                open_dec = conn.execute(
                    "SELECT 1 FROM decisions WHERE run_id = ? AND task_id = ? AND status = 'open'",
                    (run_id, task_id),
                ).fetchone()
                if open_dec is None:
                    conn.execute(
                        """
                        INSERT INTO decisions (
                            run_id, task_id, status, role, requested_permission,
                            target, reason, resolution_note, created_at, resolved_at
                        ) VALUES (?, ?, 'open', 'coordinator', 'new_scope_decision', ?, ?, NULL, ?, NULL)
                        """,
                        (
                            run_id,
                            task_id,
                            f"task:{task_id}",
                            f"Required check failed {count} times consecutively with signature {failure_sig}",
                            now,
                        ),
                    )
            self._record_trace(
                conn,
                run_id,
                "manager",
                "checkFailed",
                {"epoch": epoch, "taskId": task_id, "escalate": bool(escalated)},
                run_row["status"],
            )
            conn.execute("COMMIT;")
            return count, escalated
        except Exception:
            conn.execute("ROLLBACK;")
            raise
        finally:
            conn.close()

    def record_review_changes_requested(
        self,
        run_id: str,
        epoch: int,
        task_id: int,
        attempt_id: Optional[int] = None,
        verdict: str = "requestChanges",
    ) -> Tuple[int, bool]:
        now = utc_now()
        conn = self._connect()
        try:
            self._begin(conn)
            run_row = self._require_run(conn, run_id)
            self._require_epoch(run_row, epoch)
            task_row = conn.execute(
                "SELECT * FROM tasks WHERE run_id = ? AND task_id = ?",
                (run_id, task_id),
            ).fetchone()
            if task_row is None:
                raise InvariantViolationError(f"Unknown task {task_id}")
            if task_row["status"] != TaskStatus.VERIFIED.value:
                raise InvariantViolationError(
                    f"Cannot record review verdict in task status {task_row['status']}"
                )
            next_round = int(task_row["review_round"]) + 1
            if next_round > MAX_REVIEW_ROUNDS:
                raise InvariantViolationError("Review round cannot exceed 3")
            escalated = next_round >= MAX_REVIEW_ROUNDS
            conn.execute(
                """
                UPDATE tasks
                SET review_round = ?, reported_rev = NULL, verified_rev = NULL, pass_rev = NULL,
                    status = ?, pre_block_status = ?
                WHERE run_id = ? AND task_id = ?
                """,
                (
                    next_round,
                    TaskStatus.BLOCKED_DECISION.value if escalated else TaskStatus.READY.value,
                    TaskStatus.READY.value if escalated else None,
                    run_id,
                    task_id,
                ),
            )
            if attempt_id is not None:
                conn.execute(
                    "UPDATE attempts SET status = 'exited', outcome = ?, ended_at = ? WHERE run_id = ? AND attempt_id = ?",
                    (verdict, now, run_id, attempt_id),
                )
            if escalated:
                open_dec = conn.execute(
                    "SELECT 1 FROM decisions WHERE run_id = ? AND task_id = ? AND status = 'open'",
                    (run_id, task_id),
                ).fetchone()
                if open_dec is None:
                    conn.execute(
                        """
                        INSERT INTO decisions (
                            run_id, task_id, status, role, requested_permission,
                            target, reason, resolution_note, created_at, resolved_at
                        ) VALUES (?, ?, 'open', 'reviewer', 'new_scope_decision', ?, ?, NULL, ?, NULL)
                        """,
                        (
                            run_id,
                            task_id,
                            f"task:{task_id}",
                            f"No convergence after round {next_round} ({verdict})",
                            now,
                        ),
                    )
            self._record_trace(
                conn,
                run_id,
                "manager",
                "reviewChanges",
                {"epoch": epoch, "taskId": task_id, "escalate": bool(escalated)},
                run_row["status"],
            )
            conn.execute("COMMIT;")
            return next_round, escalated
        except Exception:
            conn.execute("ROLLBACK;")
            raise
        finally:
            conn.close()

    # ------------------------------------------------------------------
    # Completion, human decisions, cancel, Orca attach/close
    # ------------------------------------------------------------------

    def complete_task(self, run_id: str, epoch: int, task_id: int) -> TaskRecord:
        conn = self._connect()
        try:
            self._begin(conn)
            run_row = self._require_run(conn, run_id)
            self._require_epoch(run_row, epoch)
            if run_row["active_writer_attempt_id"] is not None:
                raise InvariantViolationError("Cannot complete task while a writer is active")
            t = conn.execute(
                "SELECT * FROM tasks WHERE run_id = ? AND task_id = ?",
                (run_id, task_id),
            ).fetchone()
            if t is None:
                raise InvariantViolationError(f"Unknown task {task_id}")
            if t["status"] in (TaskStatus.DONE.value, TaskStatus.REJECTED.value):
                raise InvariantViolationError(f"Task {task_id} is already terminal ({t['status']})")
            if not (
                t["reported_rev"]
                and t["reported_rev"] == t["verified_rev"]
                and t["verified_rev"] == t["pass_rev"]
            ):
                raise InvariantViolationError(
                    f"Task {task_id} lacks matching three-party evidence "
                    f"(reported={t['reported_rev']}, verified={t['verified_rev']}, pass={t['pass_rev']})"
                )
            conn.execute(
                "UPDATE tasks SET status = 'done' WHERE run_id = ? AND task_id = ?",
                (run_id, task_id),
            )
            self._record_trace(
                conn,
                run_id,
                "manager",
                "completeTask",
                {"epoch": epoch, "taskId": task_id},
                run_row["status"],
            )
            conn.execute("COMMIT;")
            row = conn.execute(
                "SELECT * FROM tasks WHERE run_id = ? AND task_id = ?",
                (run_id, task_id),
            ).fetchone()
            return self._row_to_task(row)
        except Exception:
            conn.execute("ROLLBACK;")
            raise
        finally:
            conn.close()

    def complete_run(self, run_id: str, epoch: int) -> RunRecord:
        now = utc_now()
        conn = self._connect()
        try:
            self._begin(conn)
            run_row = self._require_run(conn, run_id)
            self._require_epoch(run_row, epoch)
            if run_row["status"] in (RunStatus.COMPLETED.value, RunStatus.CANCELLED.value):
                raise InvariantViolationError(
                    f"Cannot complete run in terminal state {run_row['status']}"
                )
            if run_row["active_writer_attempt_id"] is not None:
                raise InvariantViolationError("Cannot complete run while a writer is active")
            not_done = conn.execute(
                "SELECT COUNT(*) AS c FROM tasks WHERE run_id = ? AND status != 'done'",
                (run_id,),
            ).fetchone()
            if int(not_done["c"]) > 0:
                raise InvariantViolationError(
                    "Cannot complete run while tasks remain unfinished or rejected"
                )
            conn.execute(
                """
                UPDATE runs
                SET status = 'completed', completions = completions + 1, updated_at = ?
                WHERE run_id = ?
                """,
                (now, run_id),
            )
            self._record_trace(
                conn,
                run_id,
                "manager",
                "completeRun",
                {"epoch": epoch},
                RunStatus.COMPLETED.value,
            )
            conn.execute("COMMIT;")
            return self._row_to_run(self._require_run(conn, run_id))
        except Exception:
            conn.execute("ROLLBACK;")
            raise
        finally:
            conn.close()

    def resolve_decision(
        self,
        run_id: str,
        task_id: int,
        approved: bool,
        note: str = "",
    ) -> DecisionRecord:
        now = utc_now()
        conn = self._connect()
        try:
            self._begin(conn)
            run_row = self._require_run(conn, run_id)
            dec = conn.execute(
                "SELECT * FROM decisions WHERE run_id = ? AND task_id = ? AND status = 'open'",
                (run_id, task_id),
            ).fetchone()
            if dec is None:
                raise InvariantViolationError(f"No open decision for task {task_id} in run {run_id}")
            task_row = conn.execute(
                "SELECT * FROM tasks WHERE run_id = ? AND task_id = ?",
                (run_id, task_id),
            ).fetchone()
            if task_row is None:
                raise InvariantViolationError(f"Unknown task {task_id}")

            new_dec_status = "approved" if approved else "rejected"
            conn.execute(
                """
                UPDATE decisions
                SET status = ?, resolution_note = ?, resolved_at = ?
                WHERE decision_id = ?
                """,
                (new_dec_status, note, now, dec["decision_id"]),
            )

            restore_verified = False
            if task_row["status"] == TaskStatus.BLOCKED_DECISION.value:
                if not approved:
                    # R1-01: rejected decision NEVER marks task done!
                    conn.execute(
                        "UPDATE tasks SET status = 'rejected', pre_block_status = NULL WHERE run_id = ? AND task_id = ?",
                        (run_id, task_id),
                    )
                else:
                    is_new_scope = dec["requested_permission"] == "new_scope_decision"
                    is_ro_violation = dec["requested_permission"] == "read_only_violation"
                    is_rate_limit_reset = dec["requested_permission"] in (
                        "rate_limit_recovery",
                        "fallback_harness",
                    )
                    restore_verified = (
                        not is_new_scope
                        and not is_ro_violation
                        and task_row["pre_block_status"] == TaskStatus.VERIFIED.value
                        and task_row["verified_rev"] is not None
                    )
                    if is_new_scope:
                        # F1 / R1-06: user's new scope decision starts a new milestone at round 0.
                        conn.execute(
                            """
                            UPDATE tasks
                            SET status = 'ready', review_round = 0, consecutive_failures = 0,
                                last_failure_sig = NULL, reported_rev = NULL, verified_rev = NULL,
                                pass_rev = NULL, pre_block_status = NULL
                            WHERE run_id = ? AND task_id = ?
                            """,
                            (run_id, task_id),
                        )
                    elif is_ro_violation:
                        # R2-01: after reviewer tampering, require fresh verification from ready (never stale verified_rev).
                        conn.execute(
                            """
                            UPDATE tasks
                            SET status = 'ready', reported_rev = NULL, verified_rev = NULL,
                                pass_rev = NULL, pre_block_status = NULL
                            WHERE run_id = ? AND task_id = ?
                            """,
                            (run_id, task_id),
                        )
                    else:
                        next_status = TaskStatus.VERIFIED.value if restore_verified else TaskStatus.READY.value
                        if is_rate_limit_reset:
                            fb_col = (
                                "reviewer_fallback_active"
                                if dec["role"] == "reviewer"
                                else "worker_fallback_active"
                            )
                            conn.execute(
                                f"UPDATE tasks SET status = ?, pre_block_status = NULL, {fb_col} = 0 WHERE run_id = ? AND task_id = ?",
                                (next_status, run_id, task_id),
                            )
                        else:
                            conn.execute(
                                "UPDATE tasks SET status = ?, pre_block_status = NULL WHERE run_id = ? AND task_id = ?",
                                (next_status, run_id, task_id),
                            )

            self._record_trace(
                conn,
                run_id,
                "human",
                "resolveDecision",
                {
                    "taskId": task_id,
                    "approved": bool(approved),
                    "restoreVerified": bool(restore_verified),
                },
                run_row["status"],
            )
            conn.execute("COMMIT;")
            row = conn.execute(
                "SELECT * FROM decisions WHERE decision_id = ?",
                (dec["decision_id"],),
            ).fetchone()
            return self._row_to_decision(row)
        except Exception:
            conn.execute("ROLLBACK;")
            raise
        finally:
            conn.close()

    def cancel_run(self, run_id: str) -> RunRecord:
        now = utc_now()
        conn = self._connect()
        try:
            self._begin(conn)
            run_row = self._require_run(conn, run_id)
            if run_row["status"] == RunStatus.COMPLETED.value:
                conn.execute("COMMIT;")
                return self._row_to_run(run_row)
            conn.execute(
                "UPDATE runs SET status = 'cancelled', updated_at = ? WHERE run_id = ?",
                (now, run_id),
            )
            self._record_trace(conn, run_id, "human", "cancelRun", {}, RunStatus.CANCELLED.value)
            conn.execute("COMMIT;")
            return self._row_to_run(self._require_run(conn, run_id))
        except Exception:
            conn.execute("ROLLBACK;")
            raise
        finally:
            conn.close()

    def set_orca_attached(self, run_id: str, attached: bool) -> RunRecord:
        now = utc_now()
        conn = self._connect()
        try:
            self._begin(conn)
            run_row = self._require_run(conn, run_id)
            conn.execute(
                "UPDATE runs SET orca_attached = ?, updated_at = ? WHERE run_id = ?",
                (1 if attached else 0, now, run_id),
            )
            self._record_trace(
                conn,
                run_id,
                "orca",
                "orcaAttach" if attached else "orcaClose",
                {},
                run_row["status"],
            )
            conn.execute("COMMIT;")
            return self._row_to_run(self._require_run(conn, run_id))
        except Exception:
            conn.execute("ROLLBACK;")
            raise
        finally:
            conn.close()

    def record_write_attempt(
        self,
        run_id: str,
        actor: str,
        task_id: int,
        in_allowed_paths: bool,
        rev: str,
    ) -> bool:
        conn = self._connect()
        try:
            self._begin(conn)
            run_row = self._require_run(conn, run_id)
            allowed = (
                actor == "worker"
                and run_row["status"] in (RunStatus.ACTIVE.value, RunStatus.BUDGET_EXHAUSTED.value)
                and in_allowed_paths
                and run_row["active_writer_task_id"] == task_id
            )
            self._record_trace(
                conn,
                run_id,
                actor,
                "writeAttempt",
                {"taskId": task_id, "inAllowedPaths": bool(in_allowed_paths), "rev": rev},
                run_row["status"],
            )
            conn.execute("COMMIT;")
            return allowed
        except Exception:
            conn.execute("ROLLBACK;")
            raise
        finally:
            conn.close()

    def read_raw_trace_events(self, run_id: str) -> List[Dict[str, Any]]:
        with contextlib.closing(self._connect()) as conn:
            rows = conn.execute(
                "SELECT event_json FROM trace_events WHERE run_id = ? ORDER BY seq ASC",
                (run_id,),
            ).fetchall()
            return [json.loads(r["event_json"]) for r in rows]
