"""Read-only preflight capability probes before unattended task assignment.

Checks actual executable presence, required non-interactive & permission-control flags from
installed `--help` (requiring exit 0 and catching OS/timeout errors), and optional non-billing
auth status in the target worktree. Never edits harness/global config and never runs billing probes.
"""

from __future__ import annotations

from pathlib import Path
import shutil
import subprocess
from typing import Callable, Optional, Sequence

from ..supervisor import PreflightResult

CommandRunner = Callable[[Sequence[str], Optional[Path]], subprocess.CompletedProcess]


def default_runner(cmd: Sequence[str], cwd: Optional[Path] = None) -> subprocess.CompletedProcess:
    return subprocess.run(
        [str(c) for c in cmd],
        cwd=str(cwd) if cwd else None,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=20.0,
        shell=False,
        check=False,
    )


def _safe_run(
    runner: CommandRunner,
    cmd: Sequence[str],
    cwd: Path,
) -> Optional[subprocess.CompletedProcess]:
    try:
        return runner(cmd, cwd)
    except (OSError, subprocess.TimeoutExpired):
        return None


def _resolve_binary(name: str, explicit_bin: Optional[str] = None) -> Optional[str]:
    if explicit_bin:
        p = Path(explicit_bin)
        return str(p) if p.is_file() else shutil.which(explicit_bin)
    return shutil.which(name)


def probe_claude_capabilities(
    role: str,
    worktree: Path,
    *,
    binary: Optional[str] = None,
    check_auth: bool = False,
    runner: CommandRunner = default_runner,
) -> PreflightResult:
    """Verify installed Claude Code CLI supports unattended headless execution for `role`."""
    if not worktree.is_dir():
        return PreflightResult(False, "claude", role, f"Worktree does not exist: {worktree}", False)
    resolved = _resolve_binary("claude", binary)
    if not resolved:
        return PreflightResult(False, "claude", role, "claude executable not found on PATH", False)

    help_proc = _safe_run(runner, [resolved, "--help"], worktree)
    if help_proc is None:
        return PreflightResult(False, "claude", role, "claude --help failed to execute or timed out", False)
    if help_proc.returncode != 0:
        return PreflightResult(
            False, "claude", role, f"claude --help exited {help_proc.returncode}", False
        )

    help_text = (help_proc.stdout or "") + "\n" + (help_proc.stderr or "")
    required_flags = [
        "--print",
        "--output-format",
        "--permission-mode",
        "--permission-prompts",
        "--disallowedTools",
        "--max-budget-usd",
        "--resume",
        "--verbose",
    ]
    if role == "reviewer":
        required_flags.extend(["--restricted", "--strict-mcp-config", "--tools"])
    missing = [flag for flag in required_flags if flag not in help_text]
    if missing:
        return PreflightResult(
            False,
            "claude",
            role,
            f"Installed claude CLI lacks required unattended flags: {', '.join(missing)}",
            False,
        )

    if check_auth:
        auth_proc = _safe_run(runner, [resolved, "auth", "status"], worktree)
        if auth_proc is None or auth_proc.returncode != 0:
            rc = auth_proc.returncode if auth_proc is not None else "exec-error"
            return PreflightResult(
                False,
                "claude",
                role,
                f"claude auth status failed ({rc}); login required before unattended run",
                False,
            )

    return PreflightResult(
        True,
        "claude",
        role,
        f"claude verified for unattended role={role} (--permission-prompts none supported)",
        True,
    )


def probe_codex_capabilities(
    role: str,
    worktree: Path,
    *,
    binary: Optional[str] = None,
    check_auth: bool = False,
    runner: CommandRunner = default_runner,
) -> PreflightResult:
    """Verify installed Codex CLI supports non-interactive sandboxed execution and resume."""
    if not worktree.is_dir():
        return PreflightResult(False, "codex", role, f"Worktree does not exist: {worktree}", False)
    resolved = _resolve_binary("codex", binary)
    if not resolved:
        return PreflightResult(False, "codex", role, "codex executable not found on PATH", False)

    help_proc = _safe_run(runner, [resolved, "exec", "--help"], worktree)
    if help_proc is None or help_proc.returncode != 0:
        rc = help_proc.returncode if help_proc is not None else "exec-error"
        return PreflightResult(False, "codex", role, f"codex exec --help failed ({rc})", False)

    help_text = (help_proc.stdout or "") + "\n" + (help_proc.stderr or "")
    required_flags = ["--json", "--sandbox", "--cd", "resume"]
    missing = [flag for flag in required_flags if flag not in help_text]
    if missing:
        return PreflightResult(
            False,
            "codex",
            role,
            f"Installed codex exec lacks required unattended flags: {', '.join(missing)}",
            False,
        )

    if role == "reviewer" and "read-only" not in help_text:
        return PreflightResult(
            False,
            "codex",
            role,
            "Installed codex exec does not advertise read-only sandbox for reviewer",
            False,
        )

    resume_proc = _safe_run(runner, [resolved, "exec", "resume", "--help"], worktree)
    if resume_proc is None or resume_proc.returncode != 0:
        rc = resume_proc.returncode if resume_proc is not None else "exec-error"
        return PreflightResult(False, "codex", role, f"codex exec resume --help failed ({rc})", False)
    resume_text = (resume_proc.stdout or "") + "\n" + (resume_proc.stderr or "")
    if "--json" not in resume_text or "--config" not in resume_text:
        return PreflightResult(
            False,
            "codex",
            role,
            "Installed codex exec resume lacks --json or --config override support",
            False,
        )

    if check_auth:
        auth_proc = _safe_run(runner, [resolved, "login", "status"], worktree)
        if auth_proc is None or auth_proc.returncode != 0:
            rc = auth_proc.returncode if auth_proc is not None else "exec-error"
            return PreflightResult(
                False,
                "codex",
                role,
                f"codex login status failed ({rc}); login required before unattended run",
                False,
            )

    return PreflightResult(
        True,
        "codex",
        role,
        f"codex exec verified for unattended role={role} (-s {'read-only' if role == 'reviewer' else 'workspace-write'})",
        True,
    )


def probe_agy_capabilities(
    role: str,
    worktree: Path,
    *,
    binary: Optional[str] = None,
    check_auth: bool = False,
    runner: CommandRunner = default_runner,
) -> PreflightResult:
    """Verify installed Antigravity CLI (`agy`) supports unattended print mode & session-only deny rules."""
    if not worktree.is_dir():
        return PreflightResult(False, "agy", role, f"Worktree does not exist: {worktree}", False)
    resolved = _resolve_binary("agy", binary)
    if not resolved:
        return PreflightResult(False, "agy", role, "agy executable not found on PATH", False)

    help_proc = _safe_run(runner, [resolved, "--help"], worktree)
    if help_proc is None:
        return PreflightResult(False, "agy", role, "agy --help failed to execute or timed out", False)
    if help_proc.returncode != 0:
        return PreflightResult(False, "agy", role, f"agy --help exited {help_proc.returncode}", False)

    help_text = (help_proc.stdout or "") + "\n" + (help_proc.stderr or "")
    required_flags = [
        "--input-format",
        "--output-format",
        "--mode",
        "--model",
        "--effort",
        "--resume",
        "--sandbox",
        "--settings",
        "--disable-slash-commands",
        "--print-timeout",
    ]
    missing = [flag for flag in required_flags if flag not in help_text]
    if missing:
        return PreflightResult(
            False,
            "agy",
            role,
            f"Installed agy CLI lacks required unattended flags: {', '.join(missing)}",
            False,
        )

    if check_auth:
        auth_proc = _safe_run(runner, [resolved, "login", "--status"], worktree)
        if auth_proc is None or auth_proc.returncode != 0:
            rc = auth_proc.returncode if auth_proc is not None else "exec-error"
            return PreflightResult(
                False,
                "agy",
                role,
                f"agy login --status failed ({rc}); run `agy login` before unattended run",
                False,
            )

    return PreflightResult(
        True,
        "agy",
        role,
        f"agy verified for unattended role={role} (--settings deny rules + --sandbox supported)",
        True,
    )
