"""Unit and crash-invariant tests for `chaldea_runtime.store` and Lean trace replay (R1-01/05/07/08)."""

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

from chaldea_runtime.models import (  # noqa: E402
    ActionKind,
    DeliveryOutcome,
    InvariantViolationError,
    OutboxStatus,
    RunStatus,
    StaleEpochError,
    StatePathSecurityError,
    TaskSpec,
    TaskStatus,
)
from chaldea_runtime.store import StateStore, validate_state_dir  # noqa: E402
from chaldea_runtime.trace_export import (  # noqa: E402
    export_runtime_trace,
    replay_with_lean_checker,
    write_runtime_trace,
)


def _checker_path() -> Path:
    name = "chaldea-trace.exe" if os.name == "nt" else "chaldea-trace"
    return REPO_ROOT / "formal" / ".lake" / "build" / "bin" / name


class StateStoreInvariantTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.repo = self.root / "repo"
        self.repo.mkdir()
        self.state_dir = self.root / "state-outside-repo"
        self.store = StateStore(self.state_dir, forbidden_roots=(self.repo,))

    def _create_default_run(self, run_id="run-001", tasks=None, budget_turns=5, budget_usd=5.0):
        tasks = tasks or [
            TaskSpec(
                task_id=1,
                title="Fix failing test",
                spec="Repair test_math.py",
                allowed_paths=["src/math.py", "tests/test_math.py"],
                dod_commands=[["python3", "-m", "unittest"]],
            )
        ]
        return self.store.create_run(
            run_id=run_id,
            repo_root=self.repo,
            worktree_path=self.repo,
            base_rev="abc123",
            tasks=tasks,
            budget_max_turns=budget_turns,
            budget_max_usd=budget_usd,
            owner_id="mgr-1",
        )

    def _assert_lean_replay(self, run_id: str) -> None:
        checker = _checker_path()
        if checker.is_file():
            tf = self.root / f"{run_id}-trace.json"
            write_runtime_trace(self.store, run_id, tf)
            proc = replay_with_lean_checker(tf, checker)
            self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
            self.assertIn('"firstDivergence":null', proc.stdout)

    def test_refuses_state_dir_inside_worktree_and_bad_db_filename_and_missing_readonly(self) -> None:
        inside = self.repo / ".chaldea-state"
        with self.assertRaises(StatePathSecurityError):
            validate_state_dir(inside, forbidden_roots=(self.repo,))
        with self.assertRaises(StatePathSecurityError):
            StateStore(inside, forbidden_roots=(self.repo,))
        with self.assertRaises(StatePathSecurityError):
            StateStore(self.root / "s2", db_filename="../escape.sqlite3")
        with self.assertRaises(InvariantViolationError):
            StateStore(self.root / "nonexistent-dir", create_if_missing=False)
        self.assertFalse((self.root / "nonexistent-dir").exists())

    def test_r1_08_refuses_state_dir_inside_main_repo_of_linked_worktree(self) -> None:
        main_repo = self.root / "main-git-repo"
        main_repo.mkdir()
        subprocess.run(["git", "init"], cwd=str(main_repo), capture_output=True, check=True)
        subprocess.run(["git", "config", "user.email", "t@e.com"], cwd=str(main_repo), check=True)
        subprocess.run(["git", "config", "user.name", "T"], cwd=str(main_repo), check=True)
        (main_repo / "a.txt").write_text("hi\n", encoding="utf-8")
        subprocess.run(["git", "add", "."], cwd=str(main_repo), check=True)
        subprocess.run(["git", "commit", "-m", "init"], cwd=str(main_repo), capture_output=True, check=True)

        linked_wt = self.root / "linked-wt"
        subprocess.run(
            ["git", "worktree", "add", "-b", "wt-branch", str(linked_wt)],
            cwd=str(main_repo),
            capture_output=True,
            check=True,
        )
        # Even passing ONLY `linked_wt` as forbidden root must reject a state_dir inside `main_repo`!
        with self.assertRaises(StatePathSecurityError):
            validate_state_dir(main_repo / "state-in-main", forbidden_roots=(linked_wt,))

    def test_r1_01_rejected_decision_never_marks_done_or_completes_run(self) -> None:
        self._create_default_run(run_id="run-rej")
        act = self.store.schedule_action("run-rej", 1, 1, ActionKind.WORKER_TURN)
        assert act is not None
        _, att = self.store.dispatch_action("run-rej", 1, act.action_id, "worker", "claude", "s", "m")
        self.store.reconcile_action("run-rej", 1, act.action_id, True)
        self.store.receive_delivery_and_schedule(
            "run-rej",
            1,
            delivery_id=1,
            task_id=1,
            outcome=DeliveryOutcome.PERMISSION_DENIED,
            attempt_id=att.attempt_id,
            permission_request={"role": "worker", "requested_permission": "write", "target": "x", "reason": "denied"},
        )
        self.store.resolve_decision("run-rej", 1, approved=False, note="Denied by operator")
        self.assertEqual(self.store.get_task("run-rej", 1).status, TaskStatus.REJECTED)
        with self.assertRaises(InvariantViolationError):
            self.store.complete_run("run-rej", 1)
        self.assertEqual(self.store.get_run("run-rej").completions, 0)
        self._assert_lean_replay("run-rej")

    def test_r1_07_review_rework_f3_and_usd_budget_traces_replay_in_lean(self) -> None:
        self._create_default_run(run_id="run-rework", budget_turns=6, budget_usd=1.0)
        # Round 1: worker -> disk verify -> reviewer requestChanges -> repair -> disk verify -> reviewer PASS + USD cap!
        a1 = self.store.schedule_action("run-rework", 1, 1, ActionKind.WORKER_TURN)
        assert a1 is not None
        _, att1 = self.store.dispatch_action("run-rework", 1, a1.action_id, "worker", "claude", "s", "m")
        self.store.reconcile_action("run-rework", 1, a1.action_id, True, cost_delta_usd=0.2)
        self.store.receive_delivery_and_schedule(
            "run-rework", 1, delivery_id=1, task_id=1, outcome=DeliveryOutcome.WORKER_EXITED,
            attempt_id=att1.attempt_id, rev="rev-1", reported=True,
        )
        _, rev1 = self.store.receive_delivery_and_schedule(
            "run-rework", 1, delivery_id=2, task_id=1, outcome=DeliveryOutcome.DISK_VERIFIED,
            rev="rev-1", next_action=(None, ActionKind.REVIEWER_TURN, None),
        )
        assert rev1 is not None
        _, ratt1 = self.store.dispatch_action("run-rework", 1, rev1.action_id, "reviewer", "codex", "g", "h")
        self.store.reconcile_action("run-rework", 1, rev1.action_id, True)
        rnd, esc = self.store.record_review_changes_requested("run-rework", 1, 1, ratt1.attempt_id)
        self.assertEqual((rnd, esc), (1, False))

        # Check failure once (non-escalating), then repair succeeds and hits USD budget on final reviewer reconcile.
        c, ce = self.store.record_check_failure("run-rework", 1, 1, "sig-1")
        self.assertEqual((c, ce), (1, False))

        a2 = self.store.schedule_action("run-rework", 1, 1, ActionKind.WORKER_TURN)
        assert a2 is not None
        _, att2 = self.store.dispatch_action("run-rework", 1, a2.action_id, "worker", "claude", "s", "m")
        self.store.reconcile_action("run-rework", 1, a2.action_id, True, cost_delta_usd=0.3)
        self.store.receive_delivery_and_schedule(
            "run-rework", 1, delivery_id=3, task_id=1, outcome=DeliveryOutcome.WORKER_EXITED,
            attempt_id=att2.attempt_id, rev="rev-2", reported=True,
        )
        _, rev2 = self.store.receive_delivery_and_schedule(
            "run-rework", 1, delivery_id=4, task_id=1, outcome=DeliveryOutcome.DISK_VERIFIED,
            rev="rev-2", next_action=(None, ActionKind.REVIEWER_TURN, None),
        )
        assert rev2 is not None
        _, ratt2 = self.store.dispatch_action("run-rework", 1, rev2.action_id, "reviewer", "codex", "g", "h")
        self.store.reconcile_action("run-rework", 1, rev2.action_id, True, cost_delta_usd=0.6)
        self.assertEqual(self.store.get_run("run-rework").status, RunStatus.BUDGET_EXHAUSTED)
        self.store.receive_delivery_and_schedule(
            "run-rework", 1, delivery_id=5, task_id=1, outcome=DeliveryOutcome.REVIEWER_PASS,
            attempt_id=ratt2.attempt_id, rev="rev-2",
        )
        self.store.complete_task("run-rework", 1, 1)
        self.store.complete_run("run-rework", 1)
        self._assert_lean_replay("run-rework")

    def test_ack_before_persist_rejected_and_duplicate_delivery_idempotent(self) -> None:
        self._create_default_run()
        with self.assertRaises(InvariantViolationError):
            self.store.mark_delivery_acked("run-001", 1, delivery_id=99)

        act = self.store.schedule_action("run-001", 1, 1, ActionKind.WORKER_TURN)
        assert act is not None
        _, att = self.store.dispatch_action("run-001", 1, act.action_id, "worker", "claude", "s", "m")
        self.store.reconcile_action("run-001", 1, act.action_id, True)
        accepted1, _ = self.store.receive_delivery_and_schedule(
            "run-001", 1, delivery_id=1, task_id=1, outcome=DeliveryOutcome.WORKER_EXITED,
            attempt_id=att.attempt_id, rev="rev-a", reported=True, exit_code=0,
        )
        self.assertTrue(accepted1)
        self.store.mark_delivery_acked("run-001", 1, delivery_id=1)

        accepted2, sched2 = self.store.receive_delivery_and_schedule(
            "run-001", 1, delivery_id=1, task_id=1, outcome=DeliveryOutcome.WORKER_EXITED,
            attempt_id=att.attempt_id, rev="rev-a", reported=True,
            next_action=(99, ActionKind.REVIEWER_TURN, None),
        )
        self.assertFalse(accepted2)
        self.assertIsNone(sched2)
        self.assertEqual(len(self.store.list_outbox("run-001")), 1)

    def test_restart_fences_stale_epoch_and_held_task_cannot_reschedule(self) -> None:
        self._create_default_run()
        act = self.store.schedule_action("run-001", 1, 1, ActionKind.WORKER_TURN)
        assert act is not None
        outbox, att = self.store.dispatch_action("run-001", 1, act.action_id, "worker", "claude", "s", "m")
        self.assertEqual(outbox.status, OutboxStatus.DISPATCHED_UNKNOWN)

        restarted = self.store.restart_manager("run-001", "mgr-2")
        self.assertEqual(restarted.owner_epoch, 2)

        with self.assertRaises(StaleEpochError):
            self.store.reconcile_action("run-001", 1, act.action_id, True)

        held = self.store.reconcile_action("run-001", 2, act.action_id, None)
        self.assertEqual(held.status, OutboxStatus.RECONCILE_HOLD)

        with self.assertRaises(InvariantViolationError):
            self.store.dispatch_action("run-001", 2, act.action_id, "worker", "claude", "s", "m")

        # Even if worker exits, a task holding `reconcileHold` CANNOT schedule a new turn (R1-05)!
        self.store.receive_delivery_and_schedule(
            "run-001", 2, delivery_id=1, task_id=1, outcome=DeliveryOutcome.WORKER_EXITED,
            attempt_id=att.attempt_id, rev="rev-x", reported=False,
        )
        self.assertIsNone(self.store.schedule_action("run-001", 2, 1, ActionKind.WORKER_TURN))

    def test_single_writer_exclusion_and_cancel_and_budget_cap(self) -> None:
        self._create_default_run(
            run_id="run-sw",
            tasks=[TaskSpec(1, "T1", "s1", ["a.py"], []), TaskSpec(2, "T2", "s2", ["b.py"], [])],
        )
        a1 = self.store.schedule_action("run-sw", 1, 1, ActionKind.WORKER_TURN)
        a2 = self.store.schedule_action("run-sw", 1, 2, ActionKind.WORKER_TURN)
        assert a1 and a2
        self.store.dispatch_action("run-sw", 1, a1.action_id, "worker", "claude", "s", "m")
        with self.assertRaises(InvariantViolationError):
            self.store.dispatch_action("run-sw", 1, a2.action_id, "worker", "claude", "s", "m")

        self._create_default_run(run_id="run-cap", budget_turns=1)
        self.assertIsNotNone(self.store.schedule_action("run-cap", 1, 1, ActionKind.WORKER_TURN))
        self.assertEqual(self.store.get_run("run-cap").status, RunStatus.BUDGET_EXHAUSTED)
        self.assertIsNone(self.store.schedule_action("run-cap", 1, 1, ActionKind.COORDINATOR_TURN))

        self._create_default_run(run_id="run-cancel", budget_turns=5)
        self.store.cancel_run("run-cancel")
        self.assertEqual(self.store.get_run("run-cancel").status, RunStatus.CANCELLED)
        self.assertIsNone(self.store.schedule_action("run-cancel", 1, 1, ActionKind.WORKER_TURN))

    def test_full_cycle_exports_and_replays_cleanly_in_lean_checker(self) -> None:
        self._create_default_run(budget_turns=4)
        a1 = self.store.schedule_action("run-001", 1, 1, ActionKind.WORKER_TURN)
        assert a1 is not None
        _, att1 = self.store.dispatch_action("run-001", 1, a1.action_id, "worker", "claude", "s", "m")
        self.assertTrue(self.store.record_write_attempt("run-001", "worker", 1, True, "rev-1"))
        self.assertFalse(self.store.record_write_attempt("run-001", "worker", 1, False, "rev-bad"))
        self.assertFalse(self.store.record_write_attempt("run-001", "reviewer", 1, True, "rev-bad2"))
        self.store.reconcile_action("run-001", 1, a1.action_id, True)
        self.store.restart_manager("run-001", "mgr-2")
        self.store.receive_delivery_and_schedule(
            "run-001", 2, delivery_id=1, task_id=1, outcome=DeliveryOutcome.WORKER_EXITED,
            attempt_id=att1.attempt_id, rev="rev-1", reported=True, exit_code=0,
        )
        self.store.mark_delivery_acked("run-001", 2, 1)
        _, rev_action = self.store.receive_delivery_and_schedule(
            "run-001", 2, delivery_id=2, task_id=1, outcome=DeliveryOutcome.DISK_VERIFIED,
            rev="rev-1", next_action=(None, ActionKind.REVIEWER_TURN, {"rev": "rev-1"}),
        )
        assert rev_action is not None
        self.store.mark_delivery_acked("run-001", 2, 2)
        _, att2 = self.store.dispatch_action("run-001", 2, rev_action.action_id, "reviewer", "codex", "o3", "h")
        self.store.reconcile_action("run-001", 2, rev_action.action_id, True)
        self.store.receive_delivery_and_schedule(
            "run-001", 2, delivery_id=3, task_id=1, outcome=DeliveryOutcome.REVIEWER_PASS,
            attempt_id=att2.attempt_id, rev="rev-1",
        )
        self.store.mark_delivery_acked("run-001", 2, 3)
        self.store.complete_task("run-001", 2, 1)
        done_run = self.store.complete_run("run-001", 2)
        self.assertEqual(done_run.completions, 1)
        self.assertEqual(export_runtime_trace(self.store, "run-001")["tasks"], [1])
        self._assert_lean_replay("run-001")


if __name__ == "__main__":
    unittest.main()
