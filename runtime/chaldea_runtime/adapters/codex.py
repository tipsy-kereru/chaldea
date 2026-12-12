"""Codex CLI (`codex exec --json` / `codex exec resume`) adapter for unattended execution."""

from __future__ import annotations

import json
from pathlib import Path
import re
import shutil
import subprocess
from typing import Any, Callable, Dict, List, Optional

from ..models import AttemptRecord, OutboxRecord, RunRecord, TaskRecord
from ..process_fence import get_process_start_marker, is_pid_alive
from ..supervisor import PreflightResult, TurnResult
from .claude import (
    MODEL_ALIASES,
    RATE_LIMIT_RE,
    RESET_TIME_RE,
    SAFE_CLI_TOKEN_RE,
    _normalize_verdict,
    build_role_prompt,
    cleanup_child_process,
    validate_cli_token,
)
from .preflight import CommandRunner, default_runner, probe_codex_capabilities

PERMISSION_DENIED_RE = re.compile(
    r"(sandbox denied|permission denied|approval required|operation not permitted|read-only file system)",
    re.IGNORECASE,
)
VALID_EFFORTS = {"low", "medium", "high"}


def parse_codex_jsonl(
    stdout: str,
    stderr: str = "",
    *,
    exit_code: int = 0,
) -> Dict[str, Any]:
    """Parse `codex exec --json` JSONL events safely.

    Verdict parsing inspects ONLY the last non-reasoning agent message's final line (R1-03).
    Rate-limit classification triggers ONLY on actual error status/events (R1-04).
    """
    thread_id: Optional[str] = None
    last_agent_message: str = ""
    errors: List[str] = []

    for line in stdout.splitlines():
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            obj = json.loads(line)
        except json.JSONDecodeError:
            continue
        raw_tid = obj.get("thread_id")
        if isinstance(raw_tid, str) and SAFE_CLI_TOKEN_RE.fullmatch(raw_tid):
            thread_id = raw_tid
        ev_type = obj.get("type", "")
        if ev_type == "error" and isinstance(obj.get("message"), str):
            errors.append(obj["message"])
        elif ev_type == "turn.failed":
            err = obj.get("error")
            if isinstance(err, dict) and isinstance(err.get("message"), str):
                errors.append(err["message"])
        elif ev_type in ("item.completed", "message.completed"):
            item = obj.get("item") if isinstance(obj.get("item"), dict) else obj
            item_type = str(item.get("type", "")).lower()
            if item_type in ("reasoning", "thought", "command_execution", "tool_call"):
                continue
            if isinstance(item.get("text"), str) and item["text"].strip():
                last_agent_message = item["text"].strip()
            elif isinstance(item.get("content"), list):
                parts = [
                    p["text"]
                    for p in item["content"]
                    if isinstance(p, dict) and isinstance(p.get("text"), str) and p["text"].strip()
                ]
                if parts:
                    last_agent_message = "\n".join(parts).strip()

    err_text = "\n".join(p for p in (*errors, stderr.strip()) if p)
    errored = exit_code != 0 or bool(errors)
    rate_sources = err_text if err_text else (last_agent_message if errored else "")

    rate_limited = bool(errored and rate_sources and RATE_LIMIT_RE.search(rate_sources))
    reset_match = RESET_TIME_RE.search(rate_sources) if rate_limited else None
    perm_denied = bool(errored and err_text and PERMISSION_DENIED_RE.search(err_text))

    return {
        "session_id": thread_id,
        "text": last_agent_message,
        "errors": errors,
        "rate_limited": rate_limited,
        "rate_limit_reset": reset_match.group(1).strip() if reset_match else None,
        "permission_denied": perm_denied,
        "verdict": _normalize_verdict(last_agent_message),
    }


def build_codex_command(
    *,
    binary: str,
    worktree: Path,
    role: str,
    model: str,
    resume_session_id: Optional[str],
    effort: str = "default",
) -> List[str]:
    """Construct `shell=False` argument array for `codex exec` or `codex exec resume`."""
    sandbox = "read-only" if role == "reviewer" else "workspace-write"
    safe_model = validate_cli_token(model, "model") if model not in MODEL_ALIASES else None
    effort_args = (
        ["-c", f'model_reasoning_effort="{effort}"'] if effort in VALID_EFFORTS else []
    )

    if resume_session_id:
        safe_sid = validate_cli_token(resume_session_id, "session_id")
        cmd: List[str] = [
            binary,
            "exec",
            "resume",
            "--json",
            "-c",
            f'sandbox_mode="{sandbox}"',
            "-c",
            'approval_policy="never"',
            *effort_args,
        ]
        if safe_model:
            cmd.extend(["-m", safe_model])
        cmd.extend([safe_sid, "-"])
        return cmd

    cmd = [
        binary,
        "exec",
        "--json",
        "-C",
        str(worktree),
        "-s",
        sandbox,
        "-c",
        'approval_policy="never"',
        *effort_args,
    ]
    if safe_model:
        cmd.extend(["-m", safe_model])
    cmd.append("-")
    return cmd


class CodexAdapter:
    name = "codex"

    def __init__(
        self,
        *,
        binary: Optional[str] = None,
        check_auth: bool = False,
        timeout_seconds: float = 600.0,
        runner: CommandRunner = default_runner,
    ) -> None:
        self.binary = binary
        self.check_auth = check_auth
        self.timeout_seconds = timeout_seconds
        self._runner = runner

    def _resolved_bin(self) -> str:
        if self.binary:
            return self.binary
        found = shutil.which("codex")
        if not found:
            raise FileNotFoundError("codex binary not found on PATH")
        return found

    def preflight(self, role: str, worktree: Path, allowed_paths: List[str]) -> PreflightResult:
        return probe_codex_capabilities(
            role,
            worktree,
            binary=self.binary,
            check_auth=self.check_auth,
            runner=self._runner,
        )

    def execute_turn(
        self,
        *,
        run: RunRecord,
        task: TaskRecord,
        action: OutboxRecord,
        attempt: AttemptRecord,
        role: str,
        model: str,
        effort: str,
        resume_session_id: Optional[str],
        on_process_started: Optional[Callable[[int, Optional[str], Optional[str]], None]] = None,
    ) -> TurnResult:
        if run.budget_max_usd > 0 and run.cost_usd >= run.budget_max_usd:
            return TurnResult(status="budget_exceeded", summary="USD budget already exhausted")

        try:
            cmd = build_codex_command(
                binary=self._resolved_bin(),
                worktree=Path(run.worktree_path),
                role=role,
                model=model,
                resume_session_id=resume_session_id,
                effort=effort,
            )
            prompt = build_role_prompt(task, role, shell_disabled_for_reviewer=False)
            proc = subprocess.Popen(
                cmd,
                cwd=run.worktree_path,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                encoding="utf-8",
                errors="replace",
                shell=False,
            )
        except (ValueError, OSError) as exc:
            return TurnResult(status="failed", summary=f"Codex pre-spawn failure: {exc}"[:400])

        start_marker = get_process_start_marker(proc.pid)
        try:
            if on_process_started:
                on_process_started(proc.pid, start_marker, None)
            stdout, stderr = proc.communicate(input=prompt, timeout=self.timeout_seconds)
        except subprocess.TimeoutExpired:
            cleanup_child_process(proc, start_marker)
            return TurnResult(
                status="unknown",
                pid=proc.pid,
                pid_start_time=start_marker,
                summary="Codex process timed out; outcome unknown",
            )
        except BaseException:
            cleanup_child_process(proc, start_marker)
            raise

        parsed = parse_codex_jsonl(stdout or "", stderr or "", exit_code=proc.returncode)
        if parsed["rate_limited"]:
            return TurnResult(
                status="rate_limit",
                exit_code=proc.returncode,
                session_id=parsed["session_id"],
                pid=proc.pid,
                pid_start_time=start_marker,
                rate_limit_reset=parsed["rate_limit_reset"],
                summary="Codex reported usage/rate limit",
                raw_output=stdout or "",
            )
        if parsed["permission_denied"]:
            return TurnResult(
                status="permission_denied",
                exit_code=proc.returncode,
                session_id=parsed["session_id"],
                pid=proc.pid,
                pid_start_time=start_marker,
                permission_request={
                    "role": role,
                    "requested_permission": "sandbox_elevation",
                    "target": run.worktree_path,
                    "reason": ("; ".join(parsed["errors"]) or stderr or "Codex sandbox denied action")[:300],
                },
                summary="Codex sandbox denied action",
                raw_output=stdout or "",
            )
        if proc.returncode != 0 or parsed["errors"]:
            return TurnResult(
                status="failed",
                exit_code=proc.returncode,
                session_id=parsed["session_id"],
                pid=proc.pid,
                pid_start_time=start_marker,
                summary=("; ".join(parsed["errors"]) or stderr or parsed["text"])[:400],
                raw_output=stdout or "",
            )
        return TurnResult(
            status="completed",
            exit_code=0,
            session_id=parsed["session_id"],
            pid=proc.pid,
            pid_start_time=start_marker,
            reported=(role == "worker"),
            verdict=parsed["verdict"] if role == "reviewer" else None,
            summary=parsed["text"][:400],
            raw_output=stdout or "",
        )

    def reconcile_unknown(
        self,
        *,
        run: RunRecord,
        action: OutboxRecord,
        attempt: Optional[AttemptRecord],
    ) -> Optional[bool]:
        """Conservative reconciliation (R1-05): fail closed to `None` (`reconcileHold`) when uncertain."""
        if attempt is None:
            return False
        if attempt.pid is None:
            return None
        alive = is_pid_alive(attempt.pid, attempt.pid_start_time)
        if alive is not False:
            return None
        if attempt.session_id:
            return True
        return None
