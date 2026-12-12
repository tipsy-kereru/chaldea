"""Unit and security-regression tests for deterministic disk gate, D025 allowed-paths (R1-02), and F3."""

from __future__ import annotations

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

RUNTIME_DIR = Path(__file__).resolve().parents[1]
if str(RUNTIME_DIR) not in sys.path:
    sys.path.insert(0, str(RUNTIME_DIR))

from chaldea_runtime.disk_gate import (  # noqa: E402
    _matches_allowed_entry,
    check_allowed_paths,
    run_dod_commands,
    snapshot_worktree,
    verify_two_stable_observations,
)


def _git(cwd: Path, *args: str) -> None:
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


class DiskGateTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.repo = Path(self.tmp.name) / "repo"
        self.repo.mkdir()
        _git(self.repo, "init")
        _git(self.repo, "config", "user.email", "test@example.com")
        _git(self.repo, "config", "user.name", "Tester")
        (self.repo / "src").mkdir()
        (self.repo / "src" / "app.py").write_text("def add(a, b):\n    return a - b\n", encoding="utf-8")
        (self.repo / "secret.txt").write_text("do not edit\n", encoding="utf-8")
        _git(self.repo, "add", ".")
        _git(self.repo, "commit", "-m", "init")

    def test_two_stable_observations_detect_save_race(self) -> None:
        base = snapshot_worktree(self.repo)
        (self.repo / "src" / "app.py").write_text("def add(a, b):\n    return a + b\n", encoding="utf-8")

        stable, obs1, obs2 = verify_two_stable_observations(
            self.repo, interval_seconds=0.01, sleep_fn=lambda _: None
        )
        self.assertTrue(stable)
        self.assertEqual(obs1.rev_id, obs2.rev_id)
        self.assertNotEqual(obs2.rev_id, base.rev_id)

        def mutate_mid_wait(_: float) -> None:
            (self.repo / "src" / "app.py").write_text(
                "def add(a, b):\n    return a + b + 0\n", encoding="utf-8"
            )

        stable2, r1, r2 = verify_two_stable_observations(
            self.repo, interval_seconds=0.01, sleep_fn=mutate_mid_wait
        )
        self.assertFalse(stable2)
        self.assertNotEqual(r1.rev_id, r2.rev_id)

    def test_r1_02_dotfile_traversal_and_anchored_glob_bypasses_blocked(self) -> None:
        # Vector 1: dotfiles and '../' must NEVER normalize away via lstrip("./").
        self.assertFalse(_matches_allowed_entry(".env", "env"))
        self.assertFalse(_matches_allowed_entry(".github/workflows/verify.yml", "github/workflows/verify.yml"))
        self.assertFalse(_matches_allowed_entry("calc.py", "../calc.py"))
        self.assertTrue(_matches_allowed_entry("./src/app.py", "src/app.py"))
        self.assertTrue(_matches_allowed_entry(".env", ".env"))

        # Vector 2: globs must be root-anchored; '*' must not cross '/'.
        self.assertTrue(_matches_allowed_entry("src/app.py", "src/*.py"))
        self.assertFalse(_matches_allowed_entry("vendor/src/evil.py", "src/*.py"))
        self.assertFalse(_matches_allowed_entry("src/nested/app.py", "src/*.py"))
        self.assertFalse(_matches_allowed_entry("deep/nested/secret.py", "*.py"))
        self.assertTrue(_matches_allowed_entry("src/nested/app.py", "src/**/*.py"))
        self.assertFalse(_matches_allowed_entry("vendor/src/nested/app.py", "src/**/*.py"))

    def test_r1_02_committed_edits_and_preexisting_dirty_mutations_blocked(self) -> None:
        # Vector 3: committing out-of-scope file must NOT bypass D025!
        base = snapshot_worktree(self.repo)
        (self.repo / "secret.txt").write_text("committed bypass\n", encoding="utf-8")
        _git(self.repo, "add", "secret.txt")
        _git(self.repo, "commit", "-m", "sneaky commit")
        after_commit = snapshot_worktree(self.repo)
        ok, violations = check_allowed_paths(self.repo, base, after_commit, ["src/"])
        self.assertFalse(ok)
        self.assertIn("secret.txt", violations)
        self.assertTrue(any(v.startswith("<unauthorized-commit:") for v in violations))

        # Vector 4: mutating an already-dirty out-of-scope file must be caught via FileStatEntry hash!
        (self.repo / "secret.txt").write_text("preexisting dirty v1\n", encoding="utf-8")
        dirty_base = snapshot_worktree(self.repo)
        (self.repo / "secret.txt").write_text("tampered dirty v2\n", encoding="utf-8")
        dirty_after = snapshot_worktree(self.repo)
        ok2, violations2 = check_allowed_paths(self.repo, dirty_base, dirty_after, ["src/"])
        self.assertFalse(ok2)
        self.assertEqual(violations2, ["secret.txt"])

        # Unchanged pre-existing dirty file is still excluded (D025).
        (self.repo / "src" / "app.py").write_text("def add(a, b):\n    return a + b\n", encoding="utf-8")
        ok3, violations3 = check_allowed_paths(
            self.repo, dirty_after, snapshot_worktree(self.repo), ["src/"]
        )
        self.assertTrue(ok3, violations3)

    def test_r1_02_git_failure_and_staged_whitespace_fail_closed(self) -> None:
        not_a_repo = Path(self.tmp.name) / "not-git"
        not_a_repo.mkdir()
        bad_snap = snapshot_worktree(not_a_repo)
        self.assertFalse(bad_snap.git_ok)
        self.assertFalse(bad_snap.diff_check_ok)
        ok, violations = check_allowed_paths(not_a_repo, bad_snap, bad_snap, ["src/"])
        self.assertFalse(ok)
        self.assertEqual(violations, ["<git-status-failed>"])

        # Staged trailing whitespace triggers `git diff --cached --check` failure.
        (self.repo / "src" / "app.py").write_text("def add(a, b):   \n    return a + b\n", encoding="utf-8")
        _git(self.repo, "add", "src/app.py")
        staged_snap = snapshot_worktree(self.repo)
        self.assertFalse(staged_snap.diff_check_ok)

    def test_dod_runner_produces_consistent_f3_signatures(self) -> None:
        ok_res = run_dod_commands(self.repo, [[sys.executable, "-c", "print('ok')"]])
        self.assertTrue(ok_res.passed)
        self.assertIsNone(ok_res.failure_sig)

        f1 = run_dod_commands(self.repo, [[sys.executable, "-c", "import sys; sys.exit(1)"]])
        f2 = run_dod_commands(self.repo, [[sys.executable, "-c", "import sys; sys.exit(1)"]])
        f3 = run_dod_commands(
            self.repo, [[sys.executable, "-c", "import sys; sys.stderr.write('diff'); sys.exit(2)"]]
        )
        self.assertFalse(f1.passed)
        self.assertEqual(f1.failure_sig, f2.failure_sig)
        self.assertNotEqual(f1.failure_sig, f3.failure_sig)


if __name__ == "__main__":
    unittest.main()
