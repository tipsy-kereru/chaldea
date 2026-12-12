"""Tests for independent task scheduling and consolidated permission decision gates."""

from __future__ import annotations

from pathlib import Path
import sys
import tempfile
import unittest

RUNTIME_DIR = Path(__file__).resolve().parents[1]
if str(RUNTIME_DIR) not in sys.path:
    sys.path.insert(0, str(RUNTIME_DIR))

from chaldea_runtime.decisions import build_decision_summary, format_decision_table  # noqa: E402
from chaldea_runtime.models import (  # noqa: E402
    ActionKind,
    DeliveryOutcome,
    TaskSpec,
    TaskStatus,
)
from chaldea_runtime.scheduler import Scheduler  # noqa: E402
from chaldea_runtime.store import StateStore  # noqa: E402


class SchedulerAndDecisionsTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.repo = self.root / "repo"
        self.repo.mkdir()
        self.store = StateStore(self.root / "state", forbidden_roots=(self.repo,))
        self.scheduler = Scheduler(self.store)

    def test_blocked_task_consolidates_one_decision_and_independent_task_proceeds(self) -> None:
        self.store.create_run(
            run_id="run-indep",
            repo_root=self.repo,
            worktree_path=self.repo,
            base_rev="base0",
            tasks=[
                TaskSpec(1, "Needs extra perm", "edit outside", ["src/a.py"], []),
                TaskSpec(2, "Independent task", "edit inside", ["src/b.py"], []),
                TaskSpec(3, "Depends on task 1", "after 1", ["src/c.py"], [], depends_on=[1]),
            ],
            budget_max_turns=6,
            budget_max_usd=5.0,
            owner_id="mgr-1",
        )
        a1 = self.scheduler.schedule_next_independent_worker("run-indep", 1)
        assert a1 is not None and a1.task_id == 1
        _, att1 = self.store.dispatch_action(
            "run-indep", 1, a1.action_id, "worker", "claude", "sonnet", "m"
        )
        # Task 1 hits permission denial twice -> still only ONE open decision!
        self.store.receive_delivery_and_schedule(
            "run-indep",
            1,
            delivery_id=1,
            task_id=1,
            outcome=DeliveryOutcome.PERMISSION_DENIED,
            attempt_id=att1.attempt_id,
            permission_request={
                "role": "worker",
                "requested_permission": "write",
                "target": "infra/deploy.yaml",
                "reason": "Outside allowed_paths",
            },
        )
        self.store.receive_delivery_and_schedule(
            "run-indep",
            1,
            delivery_id=2,
            task_id=1,
            outcome=DeliveryOutcome.PERMISSION_DENIED,
            attempt_id=att1.attempt_id,
            permission_request={
                "role": "worker",
                "requested_permission": "write",
                "target": "infra/deploy.yaml",
                "reason": "Duplicate notice",
            },
        )
        open_decs = self.store.list_decisions("run-indep", open_only=True)
        self.assertEqual(len(open_decs), 1)
        self.assertEqual(open_decs[0].task_id, 1)

        # Task 3 depends on Task 1 (blocked), so only independent Task 2 is ready.
        ready = self.scheduler.list_ready_tasks("run-indep")
        self.assertEqual([t.task_id for t in ready], [2])

        # Schedule and complete Task 2 while Task 1 stays blocked.
        a2 = self.scheduler.schedule_next_independent_worker("run-indep", 1)
        assert a2 is not None and a2.task_id == 2
        _, att2 = self.store.dispatch_action(
            "run-indep", 1, a2.action_id, "worker", "claude", "sonnet", "m"
        )
        self.store.receive_delivery_and_schedule(
            "run-indep",
            1,
            delivery_id=3,
            task_id=2,
            outcome=DeliveryOutcome.WORKER_EXITED,
            attempt_id=att2.attempt_id,
            rev="rev-2",
            reported=True,
        )
        self.store.receive_delivery_and_schedule(
            "run-indep",
            1,
            delivery_id=4,
            task_id=2,
            outcome=DeliveryOutcome.DISK_VERIFIED,
            rev="rev-2",
            next_action=(None, ActionKind.REVIEWER_TURN, None),
        )
        self.store.receive_delivery_and_schedule(
            "run-indep",
            1,
            delivery_id=5,
            task_id=2,
            outcome=DeliveryOutcome.REVIEWER_PASS,
            rev="rev-2",
        )
        self.store.complete_task("run-indep", 1, 2)
        self.assertEqual(self.store.get_task("run-indep", 2).status, TaskStatus.DONE)
        self.assertEqual(self.store.get_task("run-indep", 1).status, TaskStatus.BLOCKED_DECISION)

        summary = build_decision_summary(self.store, "run-indep")
        self.assertEqual(len(summary["open_decisions"]), 1)
        self.assertEqual(len(summary["completed_tasks"]), 1)
        rendered = format_decision_table(summary)
        self.assertIn("infra/deploy.yaml", rendered)

        # Human approves decision -> Task 1 becomes READY again.
        self.store.resolve_decision("run-indep", 1, approved=True, note="Granted scope")
        self.assertEqual(self.store.get_task("run-indep", 1).status, TaskStatus.READY)
        self.assertEqual(len(self.store.list_decisions("run-indep", open_only=True)), 0)

    def test_f3_three_identical_check_failures_escalate_different_resets(self) -> None:
        self.store.create_run(
            run_id="run-f3",
            repo_root=self.repo,
            worktree_path=self.repo,
            base_rev="base0",
            tasks=[TaskSpec(1, "T1", "s1", ["a.py"], [])],
            budget_max_turns=6,
            budget_max_usd=5.0,
            owner_id="mgr-1",
        )
        c1, esc1 = self.store.record_check_failure("run-f3", 1, 1, "sig-A")
        self.assertEqual((c1, esc1), (1, False))
        c2, esc2 = self.store.record_check_failure("run-f3", 1, 1, "sig-A")
        self.assertEqual((c2, esc2), (2, False))
        # Different failure restarts count at 1 (F3).
        c3, esc3 = self.store.record_check_failure("run-f3", 1, 1, "sig-B")
        self.assertEqual((c3, esc3), (1, False))
        c4, esc4 = self.store.record_check_failure("run-f3", 1, 1, "sig-B")
        self.assertEqual((c4, esc4), (2, False))
        c5, esc5 = self.store.record_check_failure("run-f3", 1, 1, "sig-B")
        self.assertEqual((c5, esc5), (3, True))
        self.assertEqual(self.store.get_task("run-f3", 1).status, TaskStatus.BLOCKED_DECISION)
        self.assertEqual(len(self.store.list_decisions("run-f3", open_only=True)), 1)


if __name__ == "__main__":
    unittest.main()
