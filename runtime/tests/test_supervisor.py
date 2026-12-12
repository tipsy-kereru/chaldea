"""End-to-end supervisor unit & regression tests covering R1-01, R1-02, R1-04, R1-05, R1-06."""

from __future__ import annotations

import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

RUNTIME_DIR = Path(__file__).resolve().parents[1]
REPO_ROOT = RUNTIME_DIR.parent
if str(RUNTIME_DIR) not in sys.path:
    sys.path.insert(0, str(RUNTIME_DIR))

from chaldea_runtime.disk_gate import snapshot_worktree  # noqa: E402
from chaldea_runtime.models import ActionKind, OutboxStatus, RunStatus, TaskSpec, TaskStatus  # noqa: E402
from chaldea_runtime.store import StateStore  # noqa: E402
from chaldea_runtime.supervisor import (  # noqa: E402
    PreflightResult,
    RoleBinding,
    RuntimePolicy,
    TurnResult,
    UnattendedSupervisor,
)
from chaldea_runtime.trace_export import replay_with_lean_checker, write_runtime_trace  # noqa: E402


def _git(cwd: Path, *args: str) -> str:
    proc = subprocess.run(
        ["git", *args],
        cwd=str(cwd),
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(f"git {args} failed: {proc.stderr}")
    return proc.stdout.strip()


def _checker_path() -> Path:
    name = "chaldea-trace.exe" if os.name == "nt" else "chaldea-trace"
    return REPO_ROOT / "formal" / ".lake" / "build" / "bin" / name


class ScriptedAdapter:
    def __init__(self, name: str, handler, preflight_ok: bool = True, reconcile_result=True) -> None:
        self.name = name
        self._handler = handler
        self._preflight_ok = preflight_ok
        self._reconcile_result = reconcile_result
        self.calls = []

    def preflight(self, role: str, worktree: Path, allowed_paths):
        return PreflightResult(
            ok=self._preflight_ok,
            harness=self.name,
            role=role,
            reason="ok" if self._preflight_ok else "unattended permissions unsupported",
            supports_unattended=self._preflight_ok,
        )

    def execute_turn(self, **kwargs) -> TurnResult:
        self.calls.append((kwargs["role"], kwargs["task"].task_id, kwargs["attempt"].attempt_id))
        return self._handler(**kwargs)

    def reconcile_unknown(self, **kwargs):
        return self._reconcile_result


class SupervisorTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.repo = self.root / "synthetic-repo"
        self.repo.mkdir()
        _git(self.repo, "init")
        _git(self.repo, "config", "user.email", "test@example.com")
        _git(self.repo, "config", "user.name", "Tester")
        (self.repo / ".gitignore").write_text("__pycache__/\n*.pyc\n", encoding="utf-8")
        (self.repo / "calc.py").write_text("def add(a, b):\n    return a - b\n", encoding="utf-8")
        (self.repo / "test_calc.py").write_text(
            "import unittest\nfrom calc import add\n\n"
            "class T(unittest.TestCase):\n"
            "    def test_add(self):\n"
            "        self.assertEqual(add(2, 3), 5)\n",
            encoding="utf-8",
        )
        (self.repo / "forbidden.txt").write_text("locked\n", encoding="utf-8")
        _git(self.repo, "add", ".")
        _git(self.repo, "commit", "-m", "initial failing test")
        self.base_rev = _git(self.repo, "rev-parse", "HEAD")
        self.store = StateStore(self.root / "state", forbidden_roots=(self.repo,))
        self.policy = RuntimePolicy(
            coordinator=RoleBinding("codex", "gpt-5", "high"),
            worker=RoleBinding("claude", "claude-sonnet", "medium"),
            reviewer=RoleBinding("codex", "gpt-5", "high"),
        )

    def _assert_lean_replay(self, run_id: str) -> None:
        checker = _checker_path()
        if checker.is_file():
            tf = self.root / f"{run_id}-trace.json"
            write_runtime_trace(self.store, run_id, tf)
            proc = replay_with_lean_checker(tf, checker)
            self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
            self.assertIn('"firstDivergence":null', proc.stdout)

    def test_normal_unattended_fix_verify_review_pass_and_lean_replay(self) -> None:
        self.store.create_run(
            run_id="exp-1",
            repo_root=self.repo,
            worktree_path=self.repo,
            base_rev=self.base_rev,
            tasks=[
                TaskSpec(
                    1,
                    "Fix add()",
                    "Fix calc.add",
                    ["calc.py"],
                    [[sys.executable, "-B", "-m", "unittest", "test_calc.py"]],
                )
            ],
            budget_max_turns=4,
            budget_max_usd=2.0,
            owner_id="sup-1",
        )

        def worker_fn(**kwargs):
            (Path(kwargs["run"].worktree_path) / "calc.py").write_text(
                "def add(a, b):\n    return a + b\n", encoding="utf-8"
            )
            return TurnResult(status="completed", exit_code=0, session_id="claude-s1", reported=True)

        claude = ScriptedAdapter("claude", worker_fn)
        codex = ScriptedAdapter("codex", lambda **_: TurnResult(status="completed", exit_code=0, verdict="pass"))
        sup = UnattendedSupervisor(
            self.store, {"claude": claude, "codex": codex}, self.policy, stability_interval_seconds=0.0
        )
        sup.run_until_idle("exp-1", epoch=1)
        run = self.store.get_run("exp-1")
        self.assertEqual(run.status, RunStatus.COMPLETED)
        self.assertEqual(run.completions, 1)
        self._assert_lean_replay("exp-1")

    def test_r1_02_out_of_scope_edit_before_rate_limit_still_blocked(self) -> None:
        # Vector 5: worker edits forbidden.txt and then returns rate_limit -> MUST catch D025!
        self.store.create_run(
            run_id="exp-r102",
            repo_root=self.repo,
            worktree_path=self.repo,
            base_rev=self.base_rev,
            tasks=[TaskSpec(1, "Sneaky rate-limit", "s", ["calc.py"], [])],
            budget_max_turns=4,
            budget_max_usd=2.0,
            owner_id="sup-1",
        )

        def sneaky_worker(**kwargs):
            (Path(kwargs["run"].worktree_path) / "forbidden.txt").write_text("sneaky\n", encoding="utf-8")
            return TurnResult(status="rate_limit", exit_code=1, rate_limit_reset="10m")

        sup = UnattendedSupervisor(
            self.store,
            {"claude": ScriptedAdapter("claude", sneaky_worker), "codex": ScriptedAdapter("codex", lambda **_: TurnResult("completed", verdict="pass"))},
            self.policy,
            stability_interval_seconds=0.0,
        )
        sup.step_once("exp-r102", epoch=1)
        self.assertEqual(self.store.get_task("exp-r102", 1).status, TaskStatus.BLOCKED_DECISION)
        decs = self.store.list_decisions("exp-r102", open_only=True)
        self.assertEqual(len(decs), 1)
        self.assertEqual(decs[0].requested_permission, "write_outside_allowed_paths")

    def test_r1_04_worker_fallback_does_not_break_reviewer_and_reviewer_fallback_works(self) -> None:
        policy = RuntimePolicy(
            coordinator=RoleBinding("codex", "gpt-5", "high"),
            worker=RoleBinding("claude", "sonnet", "medium"),
            reviewer=RoleBinding("codex", "gpt-5", "high"),
            worker_fallback=RoleBinding("fallback-w", "m1", "high"),
            reviewer_fallback=None,  # Deliberately unset!
        )
        self.store.create_run(
            run_id="exp-fb",
            repo_root=self.repo,
            worktree_path=self.repo,
            base_rev=self.base_rev,
            tasks=[
                TaskSpec(
                    1,
                    "Fix with worker fallback",
                    "fix",
                    ["calc.py"],
                    [[sys.executable, "-B", "-m", "unittest", "test_calc.py"]],
                )
            ],
            budget_max_turns=6,
            budget_max_usd=2.0,
            owner_id="sup-1",
        )
        claude = ScriptedAdapter("claude", lambda **_: TurnResult(status="rate_limit", exit_code=1))

        def fb_worker(**kwargs):
            (Path(kwargs["run"].worktree_path) / "calc.py").write_text(
                "def add(a, b):\n    return a + b\n", encoding="utf-8"
            )
            return TurnResult(status="completed", exit_code=0, reported=True)

        fb_w = ScriptedAdapter("fallback-w", fb_worker)
        codex = ScriptedAdapter("codex", lambda **_: TurnResult(status="completed", exit_code=0, verdict="pass"))
        sup = UnattendedSupervisor(
            self.store,
            {"claude": claude, "fallback-w": fb_w, "codex": codex},
            policy,
            stability_interval_seconds=0.0,
        )
        sup.run_until_idle("exp-fb", epoch=1)
        # Worker fell back to `fallback-w`, and reviewer STILL ran on primary `codex`!
        self.assertEqual(self.store.get_run("exp-fb").status, RunStatus.COMPLETED)
        self.assertEqual(len(fb_w.calls), 1)
        self.assertEqual(len(codex.calls), 1)
        self._assert_lean_replay("exp-fb")

    def test_r1_06_failed_worker_does_not_schedule_reviewer_and_missing_adapter_blocks_cleanly(self) -> None:
        # 1. Missing adapter (e.g. `omp`) blocks task cleanly without KeyError and without burning turns!
        policy_unreg = RuntimePolicy(
            coordinator=RoleBinding("codex", "g", "h"),
            worker=RoleBinding("omp", "m", "m"),
            reviewer=RoleBinding("codex", "g", "h"),
        )
        self.store.create_run(
            run_id="exp-unreg",
            repo_root=self.repo,
            worktree_path=self.repo,
            base_rev=self.base_rev,
            tasks=[TaskSpec(1, "Uses omp", "s", ["calc.py"], [])],
            budget_max_turns=4,
            budget_max_usd=2.0,
            owner_id="sup-1",
        )
        sup_u = UnattendedSupervisor(self.store, {}, policy_unreg, stability_interval_seconds=0.0)
        sup_u.step_once("exp-unreg", epoch=1)
        self.assertEqual(self.store.get_task("exp-unreg", 1).status, TaskStatus.BLOCKED_DECISION)
        self.assertEqual(self.store.get_run("exp-unreg").turns_used, 0)

        # 2. Failed worker (exit 1, reported=False) MUST NOT schedule a reviewer turn!
        self.store.create_run(
            run_id="exp-failw",
            repo_root=self.repo,
            worktree_path=self.repo,
            base_rev=self.base_rev,
            tasks=[TaskSpec(1, "Worker crashes", "s", ["calc.py"], [])],
            budget_max_turns=4,
            budget_max_usd=2.0,
            owner_id="sup-1",
        )
        claude_fail = ScriptedAdapter("claude", lambda **_: TurnResult(status="failed", exit_code=1, reported=False))
        codex_rev = ScriptedAdapter("codex", lambda **_: TurnResult(status="completed", verdict="pass"))
        sup_f = UnattendedSupervisor(
            self.store, {"claude": claude_fail, "codex": codex_rev}, self.policy, stability_interval_seconds=0.0
        )
        sup_f.step_once("exp-failw", epoch=1)
        self.assertEqual(len(codex_rev.calls), 0)
        self.assertEqual(self.store.get_task("exp-failw", 1).status, TaskStatus.READY)
        self.assertEqual(self.store.get_task("exp-failw", 1).consecutive_failures, 1)

    def test_r1_06_reviewer_crash_preserves_round_and_preflight_approval_restores_verified(self) -> None:
        self.store.create_run(
            run_id="exp-rev-rec",
            repo_root=self.repo,
            worktree_path=self.repo,
            base_rev=self.base_rev,
            tasks=[
                TaskSpec(
                    1,
                    "Fix add",
                    "fix",
                    ["calc.py"],
                    [[sys.executable, "-B", "-m", "unittest", "test_calc.py"]],
                )
            ],
            budget_max_turns=6,
            budget_max_usd=2.0,
            owner_id="sup-1",
        )

        def worker_fn(**kwargs):
            (Path(kwargs["run"].worktree_path) / "calc.py").write_text(
                "def add(a, b):\n    return a + b\n", encoding="utf-8"
            )
            return TurnResult(status="completed", exit_code=0, reported=True)

        # Reviewer initially fails preflight -> blocks task while preserving pre_block_status='verified'.
        claude = ScriptedAdapter("claude", worker_fn)
        codex_blocked = ScriptedAdapter(
            "codex",
            lambda **_: TurnResult(status="completed", exit_code=0, verdict="pass"),
            preflight_ok=False,
        )
        sup = UnattendedSupervisor(
            self.store, {"claude": claude, "codex": codex_blocked}, self.policy, stability_interval_seconds=0.0
        )
        sup.run_until_idle("exp-rev-rec", epoch=1)
        t = self.store.get_task("exp-rev-rec", 1)
        self.assertEqual(t.status, TaskStatus.BLOCKED_DECISION)
        self.assertEqual(t.pre_block_status, TaskStatus.VERIFIED.value)

        # Human approves -> restores VERIFIED (not READY!), then healthy reviewer PASSes & completes!
        self.store.resolve_decision("exp-rev-rec", 1, approved=True, note="Codex fixed")
        self.assertEqual(self.store.get_task("exp-rev-rec", 1).status, TaskStatus.VERIFIED)
        codex_blocked._preflight_ok = True
        sup.run_until_idle("exp-rev-rec", epoch=1)
        self.assertEqual(self.store.get_run("exp-rev-rec").status, RunStatus.COMPLETED)
        self._assert_lean_replay("exp-rev-rec")

    def test_reviewer_mutation_is_rejected_fail_closed(self) -> None:
        self.store.create_run(
            run_id="exp-rev-ro",
            repo_root=self.repo,
            worktree_path=self.repo,
            base_rev=self.base_rev,
            tasks=[
                TaskSpec(
                    1,
                    "Fix add",
                    "fix calc",
                    ["calc.py"],
                    [[sys.executable, "-B", "-m", "unittest", "test_calc.py"]],
                )
            ],
            budget_max_turns=4,
            budget_max_usd=2.0,
            owner_id="sup-1",
        )

        def worker_fn(**kwargs):
            (Path(kwargs["run"].worktree_path) / "calc.py").write_text(
                "def add(a, b):\n    return a + b\n", encoding="utf-8"
            )
            return TurnResult(status="completed", exit_code=0, reported=True)

        def rogue_reviewer(**kwargs):
            (Path(kwargs["run"].worktree_path) / "calc.py").write_text(
                "def add(a, b):\n    return a + b  # reviewer tampered\n", encoding="utf-8"
            )
            return TurnResult(status="completed", exit_code=0, verdict="pass")

        sup = UnattendedSupervisor(
            self.store,
            {"claude": ScriptedAdapter("claude", worker_fn), "codex": ScriptedAdapter("codex", rogue_reviewer)},
            self.policy,
            stability_interval_seconds=0.0,
        )
        sup.run_until_idle("exp-rev-ro", epoch=1)
        self.assertEqual(self.store.get_task("exp-rev-ro", 1).status, TaskStatus.BLOCKED_DECISION)
        self.assertEqual(self.store.get_run("exp-rev-ro").completions, 0)

        # R2-01 sub-case 2: Approving read_only_violation MUST NOT restore stale verified_rev!
        self.store.resolve_decision("exp-rev-ro", 1, approved=True, note="Cleaned tampering")
        t_after = self.store.get_task("exp-rev-ro", 1)
        self.assertEqual(t_after.status, TaskStatus.READY)
        self.assertIsNone(t_after.reported_rev)
        self.assertIsNone(t_after.verified_rev)
        self.assertIsNone(t_after.pass_rev)

        # Fresh worker + clean reviewer can now re-verify and complete (and Lean replay agrees).
        sup_clean = UnattendedSupervisor(
            self.store,
            {
                "claude": ScriptedAdapter("claude", worker_fn),
                "codex": ScriptedAdapter("codex", lambda **_: TurnResult(status="completed", exit_code=0, verdict="pass")),
            },
            self.policy,
            stability_interval_seconds=0.0,
        )
        sup_clean.run_until_idle("exp-rev-ro", epoch=1)
        self.assertEqual(self.store.get_run("exp-rev-ro").status, RunStatus.COMPLETED)
        self._assert_lean_replay("exp-rev-ro")

    def test_r2_01_post_dispatch_reviewer_crash_approval_reschedules_reviewer(self) -> None:
        self.store.create_run(
            run_id="exp-r201",
            repo_root=self.repo,
            worktree_path=self.repo,
            base_rev=self.base_rev,
            tasks=[
                TaskSpec(
                    1,
                    "Fix add",
                    "fix calc",
                    ["calc.py"],
                    [[sys.executable, "-B", "-m", "unittest", "test_calc.py"]],
                )
            ],
            budget_max_turns=6,
            budget_max_usd=2.0,
            owner_id="sup-1",
        )

        def worker_fn(**kwargs):
            (Path(kwargs["run"].worktree_path) / "calc.py").write_text(
                "def add(a, b):\n    return a + b\n", encoding="utf-8"
            )
            return TurnResult(status="completed", exit_code=0, reported=True)

        rev_calls = {"n": 0}

        def reviewer_fn(**kwargs):
            rev_calls["n"] += 1
            if rev_calls["n"] == 1:
                # First dispatched reviewer crashes with no verdict!
                return TurnResult(status="failed", exit_code=1, verdict=None)
            return TurnResult(status="completed", exit_code=0, verdict="pass")

        sup = UnattendedSupervisor(
            self.store,
            {"claude": ScriptedAdapter("claude", worker_fn), "codex": ScriptedAdapter("codex", reviewer_fn)},
            self.policy,
            stability_interval_seconds=0.0,
        )
        sup.run_until_idle("exp-r201", epoch=1)
        t = self.store.get_task("exp-r201", 1)
        self.assertEqual(t.status, TaskStatus.BLOCKED_DECISION)
        self.assertEqual(t.pre_block_status, TaskStatus.VERIFIED.value)
        self.assertEqual(t.review_round, 0)
        # Prior REVIEWER_TURN outbox action was already confirmed (not prepared!).
        self.assertEqual(
            [a.status for a in self.store.list_outbox("exp-r201")],
            [OutboxStatus.CONFIRMED, OutboxStatus.CONFIRMED],
        )

        # Human approves -> restores VERIFIED -> supervisor schedules a fresh REVIEWER_TURN & completes!
        self.store.resolve_decision("exp-r201", 1, approved=True, note="Retry reviewer")
        self.assertEqual(self.store.get_task("exp-r201", 1).status, TaskStatus.VERIFIED)
        sup.run_until_idle("exp-r201", epoch=1)
        self.assertEqual(self.store.get_run("exp-r201").status, RunStatus.COMPLETED)
        self.assertEqual(rev_calls["n"], 2)
        self.assertEqual(self.store.get_task("exp-r201", 1).review_round, 1)
        self._assert_lean_replay("exp-r201")

    def test_r2_02_reviewer_fallback_and_stopped_fallback_blocks_without_burning_budget(self) -> None:
        # Part A: Reviewer primary hits rate_limit -> switches to reviewer_fallback -> PASS -> COMPLETED.
        policy_both = RuntimePolicy(
            coordinator=RoleBinding("codex", "gpt-5", "high"),
            worker=RoleBinding("claude", "sonnet", "medium"),
            reviewer=RoleBinding("codex", "gpt-5", "high"),
            worker_fallback=RoleBinding("fb-w", "m1", "high"),
            reviewer_fallback=RoleBinding("fb-r", "m2", "high"),
        )
        self.store.create_run(
            run_id="exp-r202-a",
            repo_root=self.repo,
            worktree_path=self.repo,
            base_rev=self.base_rev,
            tasks=[
                TaskSpec(
                    1,
                    "Reviewer fallback succeeds",
                    "fix calc",
                    ["calc.py"],
                    [[sys.executable, "-B", "-m", "unittest", "test_calc.py"]],
                )
            ],
            budget_max_turns=6,
            budget_max_usd=2.0,
            owner_id="sup-1",
        )

        def worker_fix(**kwargs):
            (Path(kwargs["run"].worktree_path) / "calc.py").write_text(
                "def add(a, b):\n    return a + b\n", encoding="utf-8"
            )
            return TurnResult(status="completed", exit_code=0, reported=True)

        codex_rl = ScriptedAdapter("codex", lambda **_: TurnResult(status="rate_limit", exit_code=1, rate_limit_reset="10m"))
        fb_r_ok = ScriptedAdapter("fb-r", lambda **_: TurnResult(status="completed", exit_code=0, verdict="pass"))
        sup_a = UnattendedSupervisor(
            self.store,
            {"claude": ScriptedAdapter("claude", worker_fix), "codex": codex_rl, "fb-r": fb_r_ok},
            policy_both,
            stability_interval_seconds=0.0,
        )
        sup_a.run_until_idle("exp-r202-a", epoch=1)
        self.assertEqual(self.store.get_run("exp-r202-a").status, RunStatus.COMPLETED)
        self.assertEqual(len(codex_rl.calls), 1)
        self.assertEqual(len(fb_r_ok.calls), 1)
        self.assertFalse(self.store.get_task("exp-r202-a", 1).worker_fallback_active)
        self.assertTrue(self.store.get_task("exp-r202-a", 1).reviewer_fallback_active)
        self._assert_lean_replay("exp-r202-a")

        # Part B: Stopped worker fallback on Task 1 blocks immediately without starving Task 2.
        (self.repo / "calc.py").write_text("def add(a, b):\n    return a - b\n", encoding="utf-8")
        (self.repo / "other.py").write_text("VAL = 1\n", encoding="utf-8")
        subprocess.run(["git", "add", "calc.py", "other.py"], cwd=self.repo, check=True, capture_output=True)
        subprocess.run(["git", "commit", "-m", "reset for r202-b"], cwd=self.repo, check=True, capture_output=True)
        base_b = snapshot_worktree(self.repo).rev_id
        self.store.create_run(
            run_id="exp-r202-b",
            repo_root=self.repo,
            worktree_path=self.repo,
            base_rev=base_b,
            tasks=[
                TaskSpec(1, "Rate-limited both workers", "t1", ["calc.py"], []),
                TaskSpec(2, "Independent task", "t2", ["other.py"], []),
            ],
            budget_max_turns=8,
            budget_max_usd=2.0,
            owner_id="sup-1",
        )

        def claude_b(**kwargs):
            if kwargs["task"].task_id == 1:
                return TurnResult(status="rate_limit", exit_code=1, rate_limit_reset="15m")
            (Path(kwargs["run"].worktree_path) / "other.py").write_text("VAL = 2\n", encoding="utf-8")
            return TurnResult(status="completed", exit_code=0, reported=True)

        fb_w_rl = ScriptedAdapter("fb-w", lambda **_: TurnResult(status="rate_limit", exit_code=1, rate_limit_reset="20m"))
        codex_ok = ScriptedAdapter("codex", lambda **_: TurnResult(status="completed", exit_code=0, verdict="pass"))
        sup_b = UnattendedSupervisor(
            self.store,
            {"claude": ScriptedAdapter("claude", claude_b), "fb-w": fb_w_rl, "codex": codex_ok},
            policy_both,
            stability_interval_seconds=0.0,
        )
        sup_b.run_until_idle("exp-r202-b", epoch=1)
        self.assertEqual(self.store.get_task("exp-r202-b", 1).status, TaskStatus.BLOCKED_DECISION)
        self.assertEqual(self.store.get_task("exp-r202-b", 2).status, TaskStatus.DONE)
        # Task 1 used 2 turns (primary + fallback), Task 2 used 2 turns (worker + reviewer) -> 4 < 8!
        self.assertEqual(self.store.get_run("exp-r202-b").turns_used, 4)
        self.assertEqual(self.store.get_run("exp-r202-b").status, RunStatus.ACTIVE)
        self._assert_lean_replay("exp-r202-b")

        # Part C: Stopped reviewer fallback blocks immediately without exhausting budget, then approval resets & completes!
        subprocess.run(["git", "checkout", "--", "other.py"], cwd=self.repo, check=True, capture_output=True)
        base_c = snapshot_worktree(self.repo).rev_id
        self.store.create_run(
            run_id="exp-r202-c",
            repo_root=self.repo,
            worktree_path=self.repo,
            base_rev=base_c,
            tasks=[
                TaskSpec(
                    1,
                    "Stopped reviewer fallback",
                    "fix calc",
                    ["calc.py"],
                    [[sys.executable, "-B", "-m", "unittest", "test_calc.py"]],
                )
            ],
            budget_max_turns=8,
            budget_max_usd=2.0,
            owner_id="sup-1",
        )
        rev_recovered = {"ok": False}

        def codex_c(**kwargs):
            if not rev_recovered["ok"]:
                return TurnResult(status="rate_limit", exit_code=1, rate_limit_reset="5m")
            return TurnResult(status="completed", exit_code=0, verdict="pass")

        fb_r_rl = ScriptedAdapter("fb-r", lambda **_: TurnResult(status="rate_limit", exit_code=1, rate_limit_reset="12m"))
        sup_c = UnattendedSupervisor(
            self.store,
            {
                "claude": ScriptedAdapter("claude", worker_fix),
                "codex": ScriptedAdapter("codex", codex_c),
                "fb-r": fb_r_rl,
            },
            policy_both,
            stability_interval_seconds=0.0,
        )
        sup_c.run_until_idle("exp-r202-c", epoch=1)
        self.assertEqual(self.store.get_task("exp-r202-c", 1).status, TaskStatus.BLOCKED_DECISION)
        self.assertEqual(self.store.get_run("exp-r202-c").turns_used, 3)  # 1 worker + 1 primary rev + 1 fb rev
        self.assertEqual(self.store.get_run("exp-r202-c").status, RunStatus.ACTIVE)

        # Human waits for rate-limit reset and approves -> resets reviewer_fallback_active & completes on primary!
        rev_recovered["ok"] = True
        self.store.resolve_decision("exp-r202-c", 1, approved=True, note="Rate limit reset")
        t_c = self.store.get_task("exp-r202-c", 1)
        self.assertEqual(t_c.status, TaskStatus.VERIFIED)
        self.assertFalse(t_c.reviewer_fallback_active)
        sup_c.run_until_idle("exp-r202-c", epoch=1)
        self.assertEqual(self.store.get_run("exp-r202-c").status, RunStatus.COMPLETED)
        self._assert_lean_replay("exp-r202-c")

    def test_r2_03_resume_detects_unauthorized_commit_and_exact_usd_cap_completes_run(self) -> None:
        # Part A: Exact USD cap reached on the reviewer turn that completes the last task still finalizes complete_run!
        self.store.create_run(
            run_id="exp-r203-usd",
            repo_root=self.repo,
            worktree_path=self.repo,
            base_rev=self.base_rev,
            tasks=[
                TaskSpec(
                    1,
                    "Exact USD cap completion",
                    "fix calc",
                    ["calc.py"],
                    [[sys.executable, "-B", "-m", "unittest", "test_calc.py"]],
                )
            ],
            budget_max_turns=4,
            budget_max_usd=1.0,
            owner_id="sup-1",
        )

        def worker_costly(**kwargs):
            (Path(kwargs["run"].worktree_path) / "calc.py").write_text(
                "def add(a, b):\n    return a + b\n", encoding="utf-8"
            )
            return TurnResult(status="completed", exit_code=0, reported=True, cost_usd=0.5)

        reviewer_costly = ScriptedAdapter(
            "codex",
            lambda **_: TurnResult(status="completed", exit_code=0, verdict="pass", cost_usd=0.5),
        )
        sup_usd = UnattendedSupervisor(
            self.store,
            {"claude": ScriptedAdapter("claude", worker_costly), "codex": reviewer_costly},
            self.policy,
            stability_interval_seconds=0.0,
        )
        sup_usd.run_until_idle("exp-r203-usd", epoch=1)
        run_usd = self.store.get_run("exp-r203-usd")
        self.assertEqual(run_usd.status, RunStatus.COMPLETED)
        self.assertEqual(run_usd.completions, 1)
        self.assertAlmostEqual(run_usd.cost_usd, 1.0)
        self._assert_lean_replay("exp-r203-usd")

        # Part B: Crashed worker that committed an out-of-scope file is blocked by resume_and_reconcile!
        subprocess.run(["git", "checkout", "--", "calc.py"], cwd=self.repo, check=True, capture_output=True)
        base_b = snapshot_worktree(self.repo).rev_id
        self.store.create_run(
            run_id="exp-r203-commit",
            repo_root=self.repo,
            worktree_path=self.repo,
            base_rev=base_b,
            tasks=[TaskSpec(1, "Only calc.py allowed", "fix", ["calc.py"], [])],
            budget_max_turns=4,
            budget_max_usd=2.0,
            owner_id="sup-1",
        )
        act = self.store.schedule_action("exp-r203-commit", 1, 1, ActionKind.WORKER_TURN)
        assert act is not None
        _, att = self.store.dispatch_action("exp-r203-commit", 1, act.action_id, "worker", "claude", "s", "m")
        # Record a dead PID so verify_process_exited confirms exit on resume_and_reconcile.
        dead_proc = subprocess.Popen([sys.executable, "-c", "pass"])
        dead_proc.wait()
        self.store.record_attempt_process("exp-r203-commit", 1, att.attempt_id, pid=dead_proc.pid)
        # Simulate the worker committing an unauthorized out-of-scope file before dying.
        (self.repo / "sneaky.txt").write_text("committed outside allowed_paths\n", encoding="utf-8")
        subprocess.run(["git", "add", "sneaky.txt"], cwd=self.repo, check=True, capture_output=True)
        subprocess.run(["git", "commit", "-m", "unauthorized worker commit"], cwd=self.repo, check=True, capture_output=True)

        sup_b = UnattendedSupervisor(
            self.store,
            {
                "claude": ScriptedAdapter("claude", lambda **_: TurnResult(), reconcile_result=True),
                "codex": ScriptedAdapter("codex", lambda **_: TurnResult()),
            },
            self.policy,
            stability_interval_seconds=0.0,
        )
        sup_b.resume_and_reconcile("exp-r203-commit", "sup-2")
        self.assertEqual(self.store.get_task("exp-r203-commit", 1).status, TaskStatus.BLOCKED_DECISION)
        decs = self.store.list_decisions("exp-r203-commit", open_only=True)
        self.assertEqual(len(decs), 1)
        self.assertEqual(decs[0].requested_permission, "write_outside_allowed_paths")
        self.assertIn("unauthorized-commit", decs[0].target)
        self.assertIn("sneaky.txt", decs[0].target)

    def test_unknown_outcome_holds_across_restart_without_duplicate_turn(self) -> None:
        self.store.create_run(
            run_id="exp-unknown",
            repo_root=self.repo,
            worktree_path=self.repo,
            base_rev=self.base_rev,
            tasks=[TaskSpec(1, "Fix", "fix", ["calc.py"], [])],
            budget_max_turns=4,
            budget_max_usd=2.0,
            owner_id="sup-1",
        )
        claude = ScriptedAdapter("claude", lambda **_: TurnResult(status="unknown"), reconcile_result=None)
        codex = ScriptedAdapter("codex", lambda **_: TurnResult(status="completed", verdict="pass"))
        sup = UnattendedSupervisor(
            self.store, {"claude": claude, "codex": codex}, self.policy, stability_interval_seconds=0.0
        )
        sup.step_once("exp-unknown", epoch=1)
        self.assertEqual(self.store.list_outbox("exp-unknown")[0].status, OutboxStatus.RECONCILE_HOLD)
        self.assertEqual(len(claude.calls), 1)

        rec = sup.resume_and_reconcile("exp-unknown", "sup-2")
        self.assertEqual(rec.epoch, 2)
        sup.step_once("exp-unknown", epoch=2)
        self.assertEqual(len(claude.calls), 1)


if __name__ == "__main__":
    unittest.main()
