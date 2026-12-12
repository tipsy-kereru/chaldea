"""Deterministic disk gate: two stable observations, hardened D025 allowed-paths, and F3 DoD runner."""

from __future__ import annotations

from dataclasses import dataclass
import fnmatch
import hashlib
from pathlib import Path
import subprocess
import time
from typing import Callable, Dict, List, Optional, Sequence, Set, Tuple, Union

CHUNK_SIZE = 65536


@dataclass(frozen=True)
class FileStatEntry:
    mtime_ns: int
    size: int
    sha256: str


@dataclass(frozen=True)
class WorktreeSnapshot:
    head_sha: str
    dirty_hash: str
    rev_id: str
    changed_paths: Set[str]
    file_stats: Dict[str, FileStatEntry]
    diff_check_ok: bool
    diff_stat: str
    git_ok: bool = True


@dataclass(frozen=True)
class CommandRunResult:
    command: List[str]
    cwd: str
    exit_code: int
    stdout: str
    stderr: str


@dataclass(frozen=True)
class DodResult:
    passed: bool
    failure_sig: Optional[str]
    results: List[CommandRunResult]


def _run_git(worktree: Path, args: Sequence[str]) -> subprocess.CompletedProcess:
    return subprocess.run(
        ["git", *args],
        cwd=str(worktree),
        capture_output=True,
        shell=False,
        check=False,
    )


def _sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        while True:
            chunk = fh.read(CHUNK_SIZE)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def _parse_porcelain_z(raw: bytes) -> Set[str]:
    """Parse `git status --porcelain=v1 -z -uall` output into POSIX-relative paths."""
    paths: Set[str] = set()
    if not raw:
        return paths
    tokens = raw.split(b"\x00")
    i = 0
    while i < len(tokens):
        entry = tokens[i]
        i += 1
        if not entry or len(entry) < 4:
            continue
        status = entry[:2].decode("utf-8", errors="replace")
        path = entry[3:].decode("utf-8", errors="surrogateescape")
        paths.add(path.replace("\\", "/"))
        if status[0] in ("R", "C") or status[1] in ("R", "C"):
            if i < len(tokens) and tokens[i]:
                orig = tokens[i].decode("utf-8", errors="surrogateescape")
                paths.add(orig.replace("\\", "/"))
                i += 1
    return paths


def snapshot_worktree(worktree: Path) -> WorktreeSnapshot:
    """Independently inspect a Git worktree's HEAD, dirty content hash, changed paths, and mtimes.

    Fails closed (`git_ok=False`, `diff_check_ok=False`) if `git rev-parse HEAD` or `git status`
    exits non-zero. Checks both unstaged and staged `--check`.
    """
    wt = worktree.resolve()
    head_proc = _run_git(wt, ["rev-parse", "HEAD"])
    status_proc = _run_git(wt, ["status", "--porcelain=v1", "-z", "-uall"])
    git_ok = head_proc.returncode == 0 and status_proc.returncode == 0

    head_sha = (
        head_proc.stdout.decode("utf-8", errors="replace").strip()
        if head_proc.returncode == 0
        else "GIT_ERROR"
    )
    changed_paths = _parse_porcelain_z(status_proc.stdout) if status_proc.returncode == 0 else set()

    diff_unstaged = _run_git(wt, ["diff", "--binary"]).stdout
    diff_staged = _run_git(wt, ["diff", "--cached", "--binary"]).stdout
    diff_stat = _run_git(wt, ["diff", "--stat"]).stdout.decode("utf-8", errors="replace").strip()
    diff_check_unstaged = _run_git(wt, ["diff", "--check"]).returncode == 0
    diff_check_staged = _run_git(wt, ["diff", "--cached", "--check"]).returncode == 0
    diff_check_ok = git_ok and diff_check_unstaged and diff_check_staged

    hasher = hashlib.sha256()
    hasher.update(head_sha.encode("utf-8"))
    hasher.update(b"\x00UNSTAGED\x00")
    hasher.update(diff_unstaged)
    hasher.update(b"\x00STAGED\x00")
    hasher.update(diff_staged)

    file_stats: Dict[str, FileStatEntry] = {}
    for rel in sorted(changed_paths):
        full = wt / rel
        hasher.update(b"\x00PATH\x00")
        hasher.update(rel.encode("utf-8", errors="surrogateescape"))
        if full.is_symlink():
            target = str(full.readlink())
            hasher.update(b"\x00SYMLINK\x00")
            hasher.update(target.encode("utf-8", errors="surrogateescape"))
            st = full.lstat()
            file_stats[rel] = FileStatEntry(
                mtime_ns=st.st_mtime_ns,
                size=st.st_size,
                sha256=_sha256_bytes(b"symlink:" + target.encode("utf-8", errors="surrogateescape")),
            )
        elif full.is_file():
            digest = _sha256_file(full)
            st = full.stat()
            hasher.update(b"\x00FILE\x00")
            hasher.update(digest.encode("ascii"))
            file_stats[rel] = FileStatEntry(
                mtime_ns=st.st_mtime_ns,
                size=st.st_size,
                sha256=digest,
            )
        else:
            hasher.update(b"\x00ABSENT\x00")

    dirty_hash = hasher.hexdigest()
    rev_id = f"{head_sha}:{dirty_hash[:16]}"
    return WorktreeSnapshot(
        head_sha=head_sha,
        dirty_hash=dirty_hash,
        rev_id=rev_id,
        changed_paths=changed_paths,
        file_stats=file_stats,
        diff_check_ok=diff_check_ok,
        diff_stat=diff_stat,
        git_ok=git_ok,
    )


def verify_two_stable_observations(
    worktree: Path,
    interval_seconds: float = 5.0,
    sleep_fn: Callable[[float], None] = time.sleep,
) -> Tuple[bool, WorktreeSnapshot, WorktreeSnapshot]:
    """Require two identical valid disk observations `interval_seconds` apart before review/delivery."""
    obs1 = snapshot_worktree(worktree)
    if interval_seconds > 0:
        sleep_fn(interval_seconds)
    obs2 = snapshot_worktree(worktree)
    stable = (
        obs1.git_ok
        and obs2.git_ok
        and obs1.rev_id == obs2.rev_id
        and obs1.file_stats == obs2.file_stats
        and obs1.changed_paths == obs2.changed_paths
        and obs2.diff_check_ok
    )
    return stable, obs1, obs2


def _normalize_rel_path(raw: str, *, allow_trailing_slash: bool = False) -> Optional[str]:
    """Safely normalize a relative POSIX path without corrupting dotfiles (`.env`) or `..`."""
    if not raw or "\x00" in raw:
        return None
    s = raw.replace("\\", "/")
    if s.startswith("/"):
        return None
    # Strip ONLY literal "./" prefixes, never ".env" or "../"!
    while s.startswith("./"):
        s = s[2:]
    trailing = allow_trailing_slash and s.endswith("/")
    if trailing:
        s = s[:-1]
    if not s:
        return None
    parts = s.split("/")
    for part in parts:
        if part in ("", ".", ".."):
            return None
    return "/".join(parts) + ("/" if trailing else "")


def _glob_segments_match(rel_parts: Sequence[str], pat_parts: Sequence[str]) -> bool:
    """Root-anchored segment-by-segment glob matching (`*` never crosses `/`; `**` matches 0+ segments)."""
    memo: Dict[Tuple[int, int], bool] = {}

    def dp(i: int, j: int) -> bool:
        key = (i, j)
        if key in memo:
            return memo[key]
        if i == len(rel_parts) and j == len(pat_parts):
            ans = True
        elif j == len(pat_parts):
            ans = False
        elif pat_parts[j] == "**":
            ans = dp(i, j + 1) or (i < len(rel_parts) and dp(i + 1, j))
        elif i == len(rel_parts):
            ans = False
        else:
            ans = fnmatch.fnmatchcase(rel_parts[i], pat_parts[j]) and dp(i + 1, j + 1)
        memo[key] = ans
        return ans

    return dp(0, 0)


def _matches_allowed_entry(rel_posix: str, pattern: str) -> bool:
    norm_rel = _normalize_rel_path(rel_posix, allow_trailing_slash=False)
    norm_pat = _normalize_rel_path(pattern, allow_trailing_slash=True)
    if norm_rel is None or norm_pat is None:
        return False
    if norm_pat.endswith("/"):
        return norm_rel.startswith(norm_pat)
    if norm_rel == norm_pat or norm_rel.startswith(norm_pat + "/"):
        return True
    if any(ch in norm_pat for ch in ("*", "?", "[")):
        return _glob_segments_match(norm_rel.split("/"), norm_pat.split("/"))
    return False


def _committed_paths_between(worktree: Path, base_head: str, cur_head: str) -> Optional[Set[str]]:
    proc = _run_git(worktree, ["diff", "--name-only", "-z", base_head, cur_head])
    if proc.returncode != 0:
        return None
    return {
        tok.decode("utf-8", errors="surrogateescape").replace("\\", "/")
        for tok in proc.stdout.split(b"\x00")
        if tok
    }


def check_allowed_paths(
    worktree: Path,
    baseline: Union[WorktreeSnapshot, Set[str]],
    current: Union[WorktreeSnapshot, Set[str]],
    allowed_paths: Sequence[str],
    *,
    allow_commits: bool = False,
) -> Tuple[bool, List[str]]:
    """Enforce D025: every newly modified/created/committed path must lie inside `allowed_paths`.

    Detects:
    - newly dirty/untracked paths;
    - previously dirty paths whose content hash/symlink target changed;
    - committed changes (and rejects unauthorized commits when `allow_commits=False`);
    - symlinks escaping the worktree OR pointing inside the worktree to an out-of-scope path;
    - git errors (`git_ok=False`), failing closed.
    """
    wt_resolved = worktree.resolve()
    violations: List[str] = []

    if isinstance(baseline, WorktreeSnapshot) and isinstance(current, WorktreeSnapshot):
        if not baseline.git_ok or not current.git_ok:
            return False, ["<git-status-failed>"]
        delta: Set[str] = set(current.changed_paths - baseline.changed_paths)
        # Also detect content mutations to files that were already dirty at baseline!
        for rel in baseline.changed_paths & current.changed_paths:
            b_stat = baseline.file_stats.get(rel)
            c_stat = current.file_stats.get(rel)
            if b_stat != c_stat:
                delta.add(rel)
        # Detect commits made during the turn (R1-02).
        if current.head_sha != baseline.head_sha:
            if not allow_commits:
                violations.append(f"<unauthorized-commit:{baseline.head_sha[:8]}..{current.head_sha[:8]}>")
            committed = _committed_paths_between(wt_resolved, baseline.head_sha, current.head_sha)
            if committed is None:
                violations.append("<git-diff-commit-failed>")
            else:
                delta.update(committed)
    else:
        b_set = baseline.changed_paths if isinstance(baseline, WorktreeSnapshot) else set(baseline)
        c_set = current.changed_paths if isinstance(current, WorktreeSnapshot) else set(current)
        delta = set(c_set - b_set)

    for rel in sorted(delta):
        norm_rel = _normalize_rel_path(rel)
        if norm_rel is None:
            violations.append(rel)
            continue
        full = wt_resolved / norm_rel
        try:
            resolved = full.resolve(strict=False)
            resolved_rel = resolved.relative_to(wt_resolved).as_posix()
        except ValueError:
            violations.append(rel)
            continue
        if not any(_matches_allowed_entry(norm_rel, pat) for pat in allowed_paths):
            violations.append(rel)
            continue
        # If symlink points inside worktree, its resolved target must ALSO be inside allowed_paths!
        if full.is_symlink() and not any(_matches_allowed_entry(resolved_rel, pat) for pat in allowed_paths):
            violations.append(f"{rel}->{resolved_rel}")

    return len(violations) == 0, violations


def compute_failure_signature(cmd: Sequence[str], exit_code: int, stdout: str, stderr: str) -> str:
    """Compute a deterministic F3 signature for a failed required check."""
    tail_lines = [line.strip() for line in (stderr + "\n" + stdout).splitlines() if line.strip()][-10:]
    raw = f"{' '.join(cmd)}|rc={exit_code}|" + "\n".join(tail_lines)
    return hashlib.sha256(raw.encode("utf-8", errors="replace")).hexdigest()[:16]


def run_dod_commands(
    worktree: Path,
    commands: Sequence[Sequence[str]],
    timeout_seconds: float = 300.0,
) -> DodResult:
    """Execute mandatory DoD commands (`shell=False`, UTF-8 safe) and capture per-command exits."""
    wt = worktree.resolve()
    results: List[CommandRunResult] = []
    for raw_cmd in commands:
        cmd = [str(part) for part in raw_cmd]
        if not cmd:
            return DodResult(passed=False, failure_sig="empty-command", results=results)
        try:
            proc = subprocess.run(
                cmd,
                cwd=str(wt),
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=timeout_seconds,
                shell=False,
                check=False,
            )
            res = CommandRunResult(
                command=cmd,
                cwd=str(wt),
                exit_code=proc.returncode,
                stdout=proc.stdout,
                stderr=proc.stderr,
            )
        except (OSError, subprocess.TimeoutExpired) as exc:
            res = CommandRunResult(
                command=cmd,
                cwd=str(wt),
                exit_code=124 if isinstance(exc, subprocess.TimeoutExpired) else 127,
                stdout="",
                stderr=str(exc),
            )
        results.append(res)
        if res.exit_code != 0:
            sig = compute_failure_signature(cmd, res.exit_code, res.stdout, res.stderr)
            return DodResult(passed=False, failure_sig=sig, results=results)
    return DodResult(passed=True, failure_sig=None, results=results)
