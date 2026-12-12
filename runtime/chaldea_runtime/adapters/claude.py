"""Claude Code headless adapter with role-scoped permissions and stream-json classification."""

from __future__ import annotations

import json
from pathlib import Path
import re
import shutil
import subprocess
from typing import Any, Callable, Dict, List, Optional

from ..models import AttemptRecord, OutboxRecord, RunRecord, TaskRecord
from ..process_fence import get_process_start_marker, is_pid_alive, terminate_single_pid
from ..supervisor import PreflightResult, TurnResult
from .preflight import CommandRunner, default_runner, probe_claude_capabilities

MODEL_ALIASES = {"inherit-parent", "harness-default", "default", ""}

# Strict safe token validation preventing CLI flag injection (must not start with '-' or contain whitespace).
SAFE_CLI_TOKEN_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9_.:/@-]{0,127}$")

RATE_LIMIT_RE = re.compile(
    r"(rate[\s_-]?limit|usage[\s_-]?limit|hit your limit|quota exceeded|resource[\s_-]?exhausted|too many requests|\b429\b)",
    re.IGNORECASE,
)
RESET_TIME_RE = re.compile(r"(resets?\s+(?:at|in)\s+[^\n.;]+)", re.IGNORECASE)
FINAL_VERDICT_LINE_RE = re.compile(
    r"^\s*VERDICT\s*:\s*(PASS|CONDITIONAL PASS|REQUEST CHANGES)\s*$",
    re.IGNORECASE,
)


def validate_cli_token(value: str, label: str) -> str:
    """Reject leading dashes, whitespace, or control chars before placing values on a CLI."""
    if not isinstance(value, str) or not SAFE_CLI_TOKEN_RE.fullmatch(value):
        raise ValueError(f"Unsafe {label} value rejected: {value!r}")
    return value


def _normalize_verdict(final_message: str) -> Optional[str]:
    """Parse verdict ONLY from the last non-empty standalone line of the final message (R1-03).

    Prevents quoted diff comments or earlier reasoning lines containing `VERDICT: PASS`
    from spoofing a PASS verdict.
    """
    lines = [line.strip() for line in final_message.splitlines() if line.strip()]
    if not lines:
        return None
    match = FINAL_VERDICT_LINE_RE.fullmatch(lines[-1])
    if not match:
        return None
    raw = match.group(1).upper()
    if raw == "PASS":
        return "pass"
    if raw == "CONDITIONAL PASS":
        return "conditionalPass"
    return "requestChanges"


def parse_claude_stream_json(
    stdout: str,
    stderr: str = "",
    *,
    exit_code: int = 0,
) -> Dict[str, Any]:
    """Parse `claude -p --output-format stream-json` NDJSON output safely."""
    session_id: Optional[str] = None
    cost_usd = 0.0
    final_result_text: Optional[str] = None
    last_assistant_text: Optional[str] = None
    permission_denials: List[Dict[str, Any]] = []
    is_error = False

    for line in stdout.splitlines():
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            obj = json.loads(line)
        except json.JSONDecodeError:
            continue
        raw_sid = obj.get("session_id")
        if isinstance(raw_sid, str) and SAFE_CLI_TOKEN_RE.fullmatch(raw_sid):
            session_id = raw_sid
        if isinstance(obj.get("total_cost_usd"), (int, float)):
            cost_usd = max(cost_usd, float(obj["total_cost_usd"]))
        if obj.get("is_error") is True:
            is_error = True
        denials = obj.get("permission_denials")
        if isinstance(denials, list):
            for item in denials:
                if isinstance(item, dict):
                    permission_denials.append(item)
        if obj.get("type") == "result" and isinstance(obj.get("result"), str):
            final_result_text = obj["result"]
        elif obj.get("type") == "assistant":
            msg = obj.get("message")
            if isinstance(msg, dict) and isinstance(msg.get("content"), list):
                blocks = [
                    b["text"]
                    for b in msg["content"]
                    if isinstance(b, dict) and b.get("type") == "text" and isinstance(b.get("text"), str)
                ]
                if blocks:
                    last_assistant_text = "\n".join(blocks)

    final_text = (final_result_text if final_result_text is not None else (last_assistant_text or "")).strip()

    # R1-04: Classify rate_limit ONLY when the turn actually errored (never from clean exit-0 prose!).
    errored = exit_code != 0 or is_error
    err_sources = stderr.strip()
    if errored and final_text:
        err_sources = "\n".join(p for p in (final_text, err_sources) if p)
    rate_limited = bool(errored and err_sources and RATE_LIMIT_RE.search(err_sources))
    reset_match = RESET_TIME_RE.search(err_sources) if rate_limited else None

    return {
        "session_id": session_id,
        "cost_usd": cost_usd,
        "text": final_text,
        "permission_denials": permission_denials,
        "is_error": is_error,
        "rate_limited": rate_limited,
        "rate_limit_reset": reset_match.group(1).strip() if reset_match else None,
        "verdict": _normalize_verdict(final_text),
    }


def build_claude_command(
    *,
    binary: str,
    role: str,
    model: str,
    approval: str,
    remaining_budget_usd: Optional[float],
    resume_session_id: Optional[str],
    allowed_paths: List[str],
) -> List[str]:
    """Construct `shell=False` argument array enforcing role permissions for Claude Code."""
    cmd: List[str] = [
        binary,
        "-p",
        "--output-format",
        "stream-json",
        "--verbose",
        "--permission-prompts",
        "none",
    ]
    if model not in MODEL_ALIASES:
        cmd.extend(["--model", validate_cli_token(model, "model")])
    if remaining_budget_usd is not None and remaining_budget_usd > 0:
        cmd.extend(["--max-budget-usd", f"{remaining_budget_usd:.4f}"])
    if resume_session_id:
        cmd.extend(["--resume", validate_cli_token(resume_session_id, "session_id")])

    if role == "reviewer":
        # R1-03: Ironclad read-only isolation: `--restricted` strips Bash/PowerShell/WebFetch/hooks,
        # `--strict-mcp-config` without `--mcp-config` disables all MCP servers, `--tools` pins read-only tools.
        cmd.extend(
            [
                "--restricted",
                "--strict-mcp-config",
                "--tools",
                "Read,Glob,Grep",
                "--permission-mode",
                "plan",
                "--disallowedTools",
                "Edit",
                "Write",
                "NotebookEdit",
                "Bash",
                "PowerShell",
                "WebFetch",
                "WebSearch",
                "Agent",
            ]
        )
    else:
        perm_mode = "acceptEdits" if approval == "auto" else "dontAsk"
        cmd.extend(
            [
                "--permission-mode",
                perm_mode,
                "--disallowedTools",
                "Bash(git push)",
                "Bash(git push *)",
                "Bash(git -C * push*)",
                "Bash(git merge *)",
                "Bash(git commit *)",
                "Bash(gh pr create *)",
                "Bash(gh pr merge *)",
                "PowerShell(git push*)",
                "PowerShell(git merge*)",
                "PowerShell(git commit*)",
                "PowerShell(gh pr *)",
            ]
        )
    return cmd


def cleanup_child_process(
    proc: subprocess.Popen,
    start_marker: Optional[str],
) -> None:
    """Terminate a single adapter-owned child PID (D030), reap it, and close its stdio pipes (AGY-R1-01)."""
    try:
        if proc.poll() is None:
            res = terminate_single_pid(proc.pid, expected_start_marker=start_marker, grace_seconds=1.5)
            if not res.confirmed_exited and start_marker is None and proc.poll() is None:
                try:
                    proc.kill()
                except OSError:
                    pass
        try:
            proc.wait(timeout=3.0)
        except subprocess.TimeoutExpired:
            if proc.poll() is None:
                try:
                    proc.kill()
                    proc.wait(timeout=2.0)
                except (OSError, subprocess.TimeoutExpired):
                    pass
    finally:
        for pipe in (proc.stdin, proc.stdout, proc.stderr):
            if pipe is not None:
                try:
                    pipe.close()
                except OSError:
                    pass


def build_role_prompt(
    task: TaskRecord,
    role: str,
    *,
    shell_disabled_for_reviewer: bool = True,
) -> str:
    allowed = ", ".join(task.allowed_paths) or "(none)"
    dods = "; ".join(" ".join(c) for c in task.dod_commands) or "(none)"
    if role == "reviewer":
        if shell_disabled_for_reviewer:
            ro_guidance = (
                "Do NOT modify any file and do NOT run shell/terminal commands (disabled in read-only review). "
                "Use ONLY read-only file/search tools to inspect files directly.\n"
            )
        else:
            ro_guidance = (
                "Do NOT modify any file, commit, push, or run state-changing commands. "
                "Use read-only inspection only to review the worktree diff and files.\n"
            )
        return (
            f"You are the independent READ-ONLY Chaldea reviewer for task {task.task_id}: {task.title}.\n"
            f"{ro_guidance}"
            f"Review the current worktree revision against spec: {task.spec}\n"
            f"Allowed paths: {allowed}\n"
            f"Deterministic DoD checks already verified at this revision: {dods}\n"
            f"Verified revision: {task.verified_rev}\n"
            f"Your FINAL non-empty line MUST be exactly one of: VERDICT: PASS or VERDICT: CONDITIONAL PASS "
            f"or VERDICT: REQUEST CHANGES (plain text, no backticks or trailing punctuation)."
        )
    return (
        f"You are the Chaldea worker for task {task.task_id}: {task.title}.\n"
        f"Goal: {task.spec}\n"
        f"Allowed paths ONLY (D025 — edits outside are rejected): {allowed}\n"
        f"Mandatory DoD commands: {dods}\n"
        f"Do NOT commit, push, merge, or modify files outside allowed paths.\n"
        f"Save your edits, run verification, and report summary."
    )


class ClaudeAdapter:
    name = "claude"

    def __init__(
        self,
        *,
        binary: Optional[str] = None,
        approval: str = "auto",
        check_auth: bool = False,
        timeout_seconds: float = 600.0,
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
        found = shutil.which("claude")
        if not found:
            raise FileNotFoundError("claude binary not found on PATH")
        return found

    def preflight(self, role: str, worktree: Path, allowed_paths: List[str]) -> PreflightResult:
        return probe_claude_capabilities(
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
        # R1-09: Refuse launch if USD budget is already exhausted (never clamp to $0.01 over cap).
        if run.budget_max_usd > 0 and run.cost_usd >= run.budget_max_usd:
            return TurnResult(status="budget_exceeded", summary="USD budget already exhausted")
        remaining = (run.budget_max_usd - run.cost_usd) if run.budget_max_usd > 0 else None

        try:
            cmd = build_claude_command(
                binary=self._resolved_bin(),
                role=role,
                model=model,
                approval=self.approval,
                remaining_budget_usd=remaining,
                resume_session_id=resume_session_id,
                allowed_paths=task.allowed_paths,
            )
            prompt = build_role_prompt(task, role, shell_disabled_for_reviewer=True)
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
            return TurnResult(status="failed", summary=f"Claude pre-spawn failure: {exc}"[:400])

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
                summary="Claude process timed out; outcome unknown",
            )
        except BaseException:
            cleanup_child_process(proc, start_marker)
            raise

        parsed = parse_claude_stream_json(stdout or "", stderr or "", exit_code=proc.returncode)
        if parsed["rate_limited"]:
            return TurnResult(
                status="rate_limit",
                exit_code=proc.returncode,
                session_id=parsed["session_id"],
                pid=proc.pid,
                pid_start_time=start_marker,
                cost_usd=parsed["cost_usd"],
                rate_limit_reset=parsed["rate_limit_reset"],
                summary="Claude reported usage/rate limit",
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
                    "target": json.dumps(first.get("tool_input", {}), ensure_ascii=False)[:200],
                    "reason": "Denied under non-interactive --permission-prompts none",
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
                summary=(stderr or parsed["text"])[:400],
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
            # Crash may have occurred between Popen and recording PID; hold rather than guessing never-started.
            return None
        alive = is_pid_alive(attempt.pid, attempt.pid_start_time)
        if alive is not False:
            # Still running (True) OR unverifiable (None): keep held.
            return None
        if attempt.session_id:
            return True
        return None
