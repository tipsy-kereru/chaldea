"""Antigravity CLI (`agy`) headless adapter with role-scoped `--settings` permissions and stream-json I/O."""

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
from .preflight import CommandRunner, default_runner, probe_agy_capabilities

AGY_EFFORTS = {"none", "low", "medium", "high", "xhigh", "max"}
EFFORT_ALIASES = {"default", "harness-default", "inherit-parent", ""}

# AGY-R1-05: Match agy's permission-engine phrases specifically, avoiding false positives on
# ordinary test-suite OS `PermissionError: [Errno 13] Permission denied` output.
PERMISSION_DENIED_RE = re.compile(
    r"(permission check failed|permission denied for |matches user-configured deny rule)",
    re.IGNORECASE,
)

REVIEWER_DENY_RULES = [
    "write_file(*)",
    "command(*)",
    "mcp(*)",
    "read_url(*)",
    "execute_url(*)",
]

WORKER_DENY_RULES = [
    "command(git commit*)",
    "command(git push*)",
    "command(git tag*)",
    "command(git merge*)",
    "command(git -C * commit*)",
    "command(git -C * push*)",
    "command(git -C * tag*)",
    "command(git -C * merge*)",
    "command(gh pr *)",
    "write_file(.git)",
    "write_file(.git/)",
    "write_file(.git/*)",
    "write_file(.git/**)",
    "mcp(*)",
    "execute_url(*)",
]


def build_agy_settings(role: str, approval: str = "auto") -> Dict[str, Any]:
    """Build session-only `--settings` JSON (never persisted to user settings.json)."""
    if role == "reviewer":
        return {
            "enableTerminalSandbox": True,
            "permissions": {"deny": list(REVIEWER_DENY_RULES)},
        }
    deny_rules = list(WORKER_DENY_RULES)
    if approval != "auto":
        # Non-auto approval refuses unattended writes until human approval is granted.
        deny_rules.insert(0, "write_file(*)")
        deny_rules.insert(1, "command(*)")
    return {
        "enableTerminalSandbox": True,
        "permissions": {"deny": deny_rules},
    }


def build_agy_command(
    *,
    binary: str,
    role: str,
    model: str,
    effort: str,
    approval: str,
    resume_session_id: Optional[str],
    print_timeout_seconds: float = 300.0,
) -> List[str]:
    """Construct `shell=False` argument array using `--input-format stream-json` over stdin (AGY-R1-04).

    Never places the task prompt on argv (avoids OS argv length limits and process-table exposure).
    """
    timeout_secs = max(1, int(round(print_timeout_seconds)))
    settings_json = json.dumps(build_agy_settings(role, approval), separators=(",", ":"))

    cmd: List[str] = [
        binary,
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--disable-slash-commands",
        "--sandbox",
        "--settings",
        settings_json,
        "--print-timeout",
        f"{timeout_secs}s",
    ]
    if model not in MODEL_ALIASES:
        cmd.extend(["--model", validate_cli_token(model, "model")])
    if effort not in EFFORT_ALIASES:
        if effort not in AGY_EFFORTS:
            raise ValueError(f"Unsupported agy effort value rejected: {effort!r}")
        cmd.extend(["--effort", effort])
    if role != "reviewer" and approval == "auto":
        cmd.extend(["--mode", "auto"])
    if resume_session_id:
        cmd.extend(["--resume", validate_cli_token(resume_session_id, "session_id")])
    return cmd


def build_agy_stdin_message(prompt: str) -> str:
    """Serialize one NDJSON `user` message for `agy --input-format stream-json`."""
    if "\x00" in prompt:
        raise ValueError("NUL byte rejected in prompt")
    return json.dumps({"event": "user", "message": {"content": prompt}}, ensure_ascii=False) + "\n"


def _extract_error_message(err: Any) -> str:
    if isinstance(err, dict):
        return str(err.get("message") or err.get("error") or "")
    if isinstance(err, str):
        return err
    return ""


def parse_agy_stream_json(
    stdout: str,
    stderr: str = "",
    *,
    exit_code: int = 0,
) -> Dict[str, Any]:
    """Parse `agy --output-format stream-json` NDJSON output safely."""
    conversation_id: Optional[str] = None
    cost_usd = 0.0
    final_result_text: Optional[str] = None
    step_texts: Dict[int, List[str]] = {}
    last_agent_step_idx: Optional[int] = None
    permission_denials: List[Dict[str, Any]] = []
    error_messages: List[str] = []
    is_error = False
    saw_result = False

    for line in stdout.splitlines():
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            obj = json.loads(line)
        except json.JSONDecodeError:
            continue
        if not isinstance(obj, dict):
            continue

        raw_cid = obj.get("conversation_id")
        if isinstance(raw_cid, str) and SAFE_CLI_TOKEN_RE.fullmatch(raw_cid):
            conversation_id = raw_cid

        ev_type = obj.get("event")
        if ev_type == "error":
            is_error = True
            msg = _extract_error_message(obj.get("error")) or str(obj.get("message") or "")
            if msg:
                error_messages.append(msg)
                if PERMISSION_DENIED_RE.search(msg):
                    permission_denials.append(
                        {"tool_name": "agy_event_error", "target": "", "reason": msg[:300]}
                    )
            continue

        if ev_type == "step_update":
            su = obj.get("step_update")
            if not isinstance(su, dict):
                continue
            su_cid = su.get("conversation_id")
            if isinstance(su_cid, str) and SAFE_CLI_TOKEN_RE.fullmatch(su_cid):
                conversation_id = su_cid
            step_type = su.get("step_type")
            if step_type == "agent_response":
                delta = su.get("text_delta")
                idx = su.get("step_index")
                if isinstance(delta, str) and isinstance(idx, int):
                    step_texts.setdefault(idx, []).append(delta)
                    last_agent_step_idx = idx
            elif step_type == "tool" and su.get("state") == "ERROR":
                tool_info = su.get("tool_info") if isinstance(su.get("tool_info"), dict) else {}
                msg = _extract_error_message(tool_info.get("error"))
                if msg and PERMISSION_DENIED_RE.search(msg):
                    tool_name = str(su.get("tool_name") or tool_info.get("name") or "tool_access")
                    params = tool_info.get("parameters")
                    target = json.dumps(params, ensure_ascii=False)[:200] if isinstance(params, dict) else ""
                    permission_denials.append(
                        {
                            "tool_name": tool_name,
                            "target": target,
                            "reason": msg[:300],
                        }
                    )
            continue

        if ev_type == "result":
            res = obj.get("result")
            if not isinstance(res, dict):
                continue
            saw_result = True
            res_cid = res.get("conversation_id")
            if isinstance(res_cid, str) and SAFE_CLI_TOKEN_RE.fullmatch(res_cid):
                conversation_id = res_cid
            status = res.get("status")
            if not isinstance(status, str) or status.upper() != "SUCCESS":
                is_error = True
                error_messages.append(f"agy result status={status}")
            if isinstance(res.get("response"), str):
                final_result_text = res["response"]
            res_err = _extract_error_message(res.get("error")).strip()
            if res_err:
                is_error = True
                error_messages.append(res_err)
                if PERMISSION_DENIED_RE.search(res_err):
                    permission_denials.append(
                        {"tool_name": "agy_result_error", "target": "", "reason": res_err[:300]}
                    )
            usage = res.get("usage")
            if isinstance(usage, dict) and isinstance(usage.get("cost_usd"), (int, float)):
                cost_usd = max(cost_usd, float(usage["cost_usd"]))

    # AGY-R1-05: Missing `result` event on exit 0 indicates truncated/malformed output -> fail closed!
    if not saw_result:
        is_error = True
        error_messages.append("agy stream-json output missing terminal result event")

    if final_result_text is not None:
        final_text = final_result_text.strip()
    elif last_agent_step_idx is not None:
        final_text = "".join(step_texts.get(last_agent_step_idx, [])).strip()
    else:
        final_text = ""

    # R1-04: Classify rate_limit ONLY on actual error status (never from clean exit-0 prose!).
    errored = exit_code != 0 or is_error
    err_parts = [stderr.strip()] + error_messages
    if errored and final_text:
        err_parts.append(final_text)
    err_sources = "\n".join(p for p in err_parts if p)
    rate_limited = bool(errored and err_sources and RATE_LIMIT_RE.search(err_sources))
    reset_match = RESET_TIME_RE.search(err_sources) if rate_limited else None

    return {
        "session_id": conversation_id,
        "cost_usd": cost_usd,
        "text": final_text,
        "permission_denials": permission_denials,
        "is_error": is_error,
        "saw_result": saw_result,
        "rate_limited": rate_limited,
        "rate_limit_reset": reset_match.group(1).strip() if reset_match else None,
        "verdict": _normalize_verdict(final_text),
    }


class AgyAdapter:
    name = "agy"

    def __init__(
        self,
        *,
        binary: Optional[str] = None,
        approval: str = "auto",
        check_auth: bool = False,
        timeout_seconds: float = 300.0,
        runner: CommandRunner = default_runner,
    ) -> None:
        self.binary = binary
        self.approval = approval
        self.check_auth = check_auth
        self.timeout_seconds = timeout_seconds
        self._runner = runner

    def _resolved_bin(self) -> str:
        if self.binary:
            return self.binary
        found = shutil.which("agy")
        if not found:
            raise FileNotFoundError("agy binary not found on PATH")
        return found

    def preflight(self, role: str, worktree: Path, allowed_paths: List[str]) -> PreflightResult:
        return probe_agy_capabilities(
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

        # AGY-R1-04: Catch pre-spawn errors so dispatch_action never wedges active_writer with pid=None.
        try:
            prompt = build_role_prompt(task, role, shell_disabled_for_reviewer=True)
            stdin_payload = build_agy_stdin_message(prompt)
            cmd = build_agy_command(
                binary=self._resolved_bin(),
                role=role,
                model=model,
                effort=effort,
                approval=self.approval,
                resume_session_id=resume_session_id,
                print_timeout_seconds=self.timeout_seconds,
            )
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
            return TurnResult(status="failed", summary=f"agy pre-spawn failure: {exc}"[:400])

        start_marker = get_process_start_marker(proc.pid)
        comm_timeout = self.timeout_seconds + min(30.0, max(0.5, self.timeout_seconds * 0.2))
        try:
            if on_process_started:
                on_process_started(proc.pid, start_marker, None)
            stdout, stderr = proc.communicate(input=stdin_payload, timeout=comm_timeout)
        except subprocess.TimeoutExpired:
            # AGY-R1-01: Terminate child, reap, and close pipes while preserving reconcileHold semantics.
            cleanup_child_process(proc, start_marker)
            return TurnResult(
                status="unknown",
                pid=proc.pid,
                pid_start_time=start_marker,
                summary="agy process timed out; terminated and outcome held as unknown",
            )
        except BaseException:
            # AGY-R1-01: Never leak a live child process if on_process_started raises (e.g. StaleEpochError).
            cleanup_child_process(proc, start_marker)
            raise

        parsed = parse_agy_stream_json(stdout or "", stderr or "", exit_code=proc.returncode)
        if parsed["rate_limited"]:
            return TurnResult(
                status="rate_limit",
                exit_code=proc.returncode,
                session_id=parsed["session_id"],
                pid=proc.pid,
                pid_start_time=start_marker,
                cost_usd=parsed["cost_usd"],
                rate_limit_reset=parsed["rate_limit_reset"],
                summary="agy reported usage/rate limit",
                raw_output=stdout or "",
            )
        if parsed["permission_denials"]:
            first = parsed["permission_denials"][0]
            return TurnResult(
                status="permission_denied",
                exit_code=proc.returncode,
                session_id=parsed["session_id"],
                pid=proc.pid,
                pid_start_time=start_marker,
                cost_usd=parsed["cost_usd"],
                permission_request={
                    "role": role,
                    "requested_permission": str(first.get("tool_name", "tool_access")),
                    "target": str(first.get("target", f"task:{task.task_id}")) or f"task:{task.task_id}",
                    "reason": str(first.get("reason", "Denied under agy --settings permissions")),
                },
                summary=f"Permission denied: {first.get('tool_name', 'unknown')}",
                raw_output=stdout or "",
            )
        if proc.returncode != 0 or parsed["is_error"]:
            return TurnResult(
                status="failed",
                exit_code=proc.returncode,
                session_id=parsed["session_id"],
                pid=proc.pid,
                pid_start_time=start_marker,
                cost_usd=parsed["cost_usd"],
                summary=(stderr or parsed["text"] or "agy failed without result")[:400],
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
            cost_usd=parsed["cost_usd"],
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
