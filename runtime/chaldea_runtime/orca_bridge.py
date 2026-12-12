"""Read-only Orca ADE observer bridge (D031 compliant; Orca close is decoupled from cancellation)."""

from __future__ import annotations

from dataclasses import dataclass
import json
import os
import shutil
import subprocess
import sys
from typing import Any, Callable, Dict, Optional, Sequence

from .decisions import build_decision_summary
from .models import RunStatus
from .scheduler import Scheduler
from .store import StateStore

MACOS_ORCA_BIN = "/Applications/Orca.app/Contents/Resources/bin/orca"


@dataclass(frozen=True)
class OrcaReadiness:
    available: bool
    ready: bool
    binary: Optional[str]
    app_running: bool
    runtime_reachable: bool
    runtime_state: Optional[str]
    caller_session_id: Optional[str]
    reason: str


def resolve_orca_binary(
    *,
    env: Optional[Dict[str, str]] = None,
    platform_name: Optional[str] = None,
    which_fn: Callable[[str], Optional[str]] = shutil.which,
    exists_fn: Callable[[str], bool] = os.path.isfile,
) -> Optional[str]:
    """Resolve Orca CLI executable per D031 (`orca-cli` rules, no silent fallthrough).

    1. `ORCA_CLI_COMMAND` if set (no silent fallthrough if missing).
    2. `orca-dev` ONLY when `ORCA_DEV_REPO_ROOT` is set (no silent fallthrough if missing).
    3. On Linux outside an Orca terminal, ONLY `orca-ide` (never bare `orca` screen reader).
    4. Otherwise platform `orca` on PATH, or macOS app bundle fallback.
    """
    e = env if env is not None else os.environ
    plat = platform_name if platform_name is not None else sys.platform

    override = e.get("ORCA_CLI_COMMAND", "").strip()
    if override:
        return override if exists_fn(override) else which_fn(override)

    if e.get("ORCA_DEV_REPO_ROOT", "").strip():
        # D031 / R1-09: never silently fall through to production `orca` when dev root is configured.
        return which_fn("orca-dev")

    if plat.startswith("linux"):
        return which_fn("orca-ide")

    found = which_fn("orca")
    if found:
        return found
    if plat == "darwin" and exists_fn(MACOS_ORCA_BIN):
        return MACOS_ORCA_BIN
    return None


def probe_orca_readiness(
    *,
    binary: Optional[str] = None,
    runner: Optional[Callable[[Sequence[str]], subprocess.CompletedProcess]] = None,
) -> OrcaReadiness:
    """Inspect `orca status --json` strictly read-only; NEVER auto-runs `orca open`."""
    resolved = binary if binary is not None else resolve_orca_binary()
    if not resolved:
        return OrcaReadiness(
            available=False,
            ready=False,
            binary=None,
            app_running=False,
            runtime_reachable=False,
            runtime_state=None,
            caller_session_id=None,
            reason="orca CLI not installed or not resolved on host",
        )

    exec_fn = runner or (
        lambda cmd: subprocess.run(
            [str(c) for c in cmd],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=10.0,
            shell=False,
            check=False,
        )
    )
    try:
        proc = exec_fn([resolved, "status", "--json"])
    except (OSError, subprocess.TimeoutExpired) as exc:
        return OrcaReadiness(
            available=True,
            ready=False,
            binary=resolved,
            app_running=False,
            runtime_reachable=False,
            runtime_state=None,
            caller_session_id=None,
            reason=f"orca status failed: {exc}",
        )

    if proc.returncode != 0:
        return OrcaReadiness(
            available=True,
            ready=False,
            binary=resolved,
            app_running=False,
            runtime_reachable=False,
            runtime_state=None,
            caller_session_id=None,
            reason=f"orca status exited {proc.returncode}: {(proc.stderr or proc.stdout).strip()[:200]}",
        )

    try:
        data = json.loads(proc.stdout)
    except json.JSONDecodeError as exc:
        return OrcaReadiness(
            available=True,
            ready=False,
            binary=resolved,
            app_running=False,
            runtime_reachable=False,
            runtime_state=None,
            caller_session_id=None,
            reason=f"orca status returned invalid JSON: {exc}",
        )

    payload = data.get("result") if isinstance(data.get("result"), dict) else data
    app = payload.get("app") if isinstance(payload.get("app"), dict) else {}
    rt = payload.get("runtime") if isinstance(payload.get("runtime"), dict) else {}
    caller = payload.get("caller") if isinstance(payload.get("caller"), dict) else {}

    app_running = bool(app.get("running"))
    rt_reachable = bool(rt.get("reachable"))
    rt_state = rt.get("state") if isinstance(rt.get("state"), str) else None
    caller_sid = caller.get("orcaSessionId") if isinstance(caller.get("orcaSessionId"), str) else None
    ready = app_running and (rt_reachable or rt_state == "ready")
    reason = "ready" if ready else f"app.running={app_running}, runtime.reachable={rt_reachable}, state={rt_state}"

    return OrcaReadiness(
        available=True,
        ready=ready,
        binary=resolved,
        app_running=app_running,
        runtime_reachable=rt_reachable,
        runtime_state=rt_state,
        caller_session_id=caller_sid,
        reason=reason,
    )


def observe_run_snapshot(
    store: StateStore,
    run_id: str,
    *,
    probe_orca: bool = True,
    orca_readiness: Optional[OrcaReadiness] = None,
) -> Dict[str, Any]:
    """Build a read-only observation snapshot of `run_id` for CLI or Orca ADE display."""
    run = store.get_run(run_id)
    tasks = store.list_tasks(run_id)
    attempts = store.list_attempts(run_id)
    sched = Scheduler(store)
    decision_summary = build_decision_summary(store, run_id)

    active_worker = None
    if run.active_writer_attempt_id is not None:
        att = next((a for a in attempts if a.attempt_id == run.active_writer_attempt_id), None)
        if att is not None:
            active_worker = {
                "attempt_id": att.attempt_id,
                "task_id": att.task_id,
                "role": att.role,
                "harness": att.harness,
                "model": att.model,
                "pid": att.pid,
                "session_id": att.session_id,
                "started_at": att.started_at,
            }

    unknowns = sched.list_unknown_actions(run_id)
    held = sched.list_held_actions(run_id)
    open_decs = decision_summary["open_decisions"]

    if run.status == RunStatus.COMPLETED:
        waiting_reason = "completed"
    elif run.status == RunStatus.CANCELLED:
        waiting_reason = "cancelled"
    elif run.status == RunStatus.BUDGET_EXHAUSTED:
        waiting_reason = "budget_exhausted"
    elif run.status == RunStatus.ESCALATED:
        waiting_reason = "escalated"
    elif unknowns:
        waiting_reason = f"reconciling_unknown_actions:{[a.action_id for a in unknowns]}"
    elif held:
        waiting_reason = f"reconcile_hold:{[a.action_id for a in held]}"
    elif active_worker is not None:
        waiting_reason = f"worker_running:task={active_worker['task_id']},attempt={active_worker['attempt_id']}"
    elif open_decs and not sched.list_ready_tasks(run_id):
        waiting_reason = f"waiting_human_decisions:{[d['decision_id'] for d in open_decs]}"
    elif open_decs:
        waiting_reason = f"partial_decisions_open:{[d['decision_id'] for d in open_decs]}_independent_tasks_ready"
    else:
        waiting_reason = "ready"

    orca_info: Optional[Dict[str, Any]] = None
    if orca_readiness is not None:
        rd = orca_readiness
        orca_info = {
            "available": rd.available,
            "ready": rd.ready,
            "binary": rd.binary,
            "reason": rd.reason,
            "attached": run.orca_attached,
        }
    elif probe_orca:
        rd = probe_orca_readiness()
        orca_info = {
            "available": rd.available,
            "ready": rd.ready,
            "binary": rd.binary,
            "reason": rd.reason,
            "attached": run.orca_attached,
        }

    return {
        "run_id": run.run_id,
        "status": run.status.value,
        "owner_epoch": run.owner_epoch,
        "owner_id": run.owner_id,
        "worktree_path": run.worktree_path,
        "base_rev": run.base_rev,
        "last_progress_at": run.lease_heartbeat_at,
        "updated_at": run.updated_at,
        "turns_used": run.turns_used,
        "budget_max_turns": run.budget_max_turns,
        "cost_usd": run.cost_usd,
        "budget_max_usd": run.budget_max_usd,
        "completions": run.completions,
        "active_worker": active_worker,
        "waiting_reason": waiting_reason,
        "tasks": [
            {
                "task_id": t.task_id,
                "title": t.title,
                "status": t.status.value,
                "review_round": t.review_round,
                "reported_rev": t.reported_rev,
                "verified_rev": t.verified_rev,
                "pass_rev": t.pass_rev,
            }
            for t in tasks
        ],
        "open_decisions": open_decs,
        "held_actions": [
            {"action_id": a.action_id, "task_id": a.task_id, "status": a.status.value}
            for a in held
        ],
        "orca": orca_info,
    }


def attach_orca(store: StateStore, run_id: str) -> Dict[str, Any]:
    store.set_orca_attached(run_id, True)
    return observe_run_snapshot(store, run_id, probe_orca=True)


def detach_orca(store: StateStore, run_id: str) -> Dict[str, Any]:
    store.set_orca_attached(run_id, False)
    return observe_run_snapshot(store, run_id, probe_orca=False)
