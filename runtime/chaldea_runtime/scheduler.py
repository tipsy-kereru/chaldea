"""DAG-aware task scheduler and outbox coordinator helpers."""

from __future__ import annotations

from typing import List, Optional, Set

from .models import ActionKind, OutboxRecord, OutboxStatus, RunStatus, TaskRecord, TaskStatus
from .store import StateStore


class Scheduler:
    """Selects ready independent tasks and pending outbox work without blocking on unrelated gates."""

    def __init__(self, store: StateStore) -> None:
        self.store = store

    def held_task_ids(self, run_id: str) -> Set[int]:
        """Tasks that have an unreconciled `dispatchedUnknown` or `reconcileHold` action (R1-05)."""
        return {
            act.task_id
            for act in self.store.list_outbox(run_id)
            if act.status in (OutboxStatus.DISPATCHED_UNKNOWN, OutboxStatus.RECONCILE_HOLD)
        }

    def list_ready_tasks(self, run_id: str) -> List[TaskRecord]:
        """Return READY tasks whose declared `depends_on` prerequisites are all DONE (not REJECTED)
        and that do not hold an unknown/held outbox action.
        """
        run = self.store.get_run(run_id)
        if run.status != RunStatus.ACTIVE:
            return []
        tasks = self.store.list_tasks(run_id)
        held_ids = self.held_task_ids(run_id)
        done_ids = {t.task_id for t in tasks if t.status == TaskStatus.DONE}
        ready: List[TaskRecord] = []
        for task in tasks:
            if task.status != TaskStatus.READY or task.task_id in held_ids:
                continue
            if all(dep in done_ids for dep in task.depends_on):
                ready.append(task)
        return ready

    def pick_next_ready_task(self, run_id: str) -> Optional[TaskRecord]:
        ready = self.list_ready_tasks(run_id)
        return ready[0] if ready else None

    def list_verified_tasks_needing_review(self, run_id: str) -> List[TaskRecord]:
        """Return VERIFIED tasks without a pass_rev, held action, or pending REVIEWER_TURN (R2-01)."""
        run = self.store.get_run(run_id)
        if run.status != RunStatus.ACTIVE:
            return []
        tasks = self.store.list_tasks(run_id)
        held_ids = self.held_task_ids(run_id)
        done_ids = {t.task_id for t in tasks if t.status == TaskStatus.DONE}
        pending_reviewer_tasks = {
            a.task_id
            for a in self.store.list_outbox(run_id)
            if a.status == OutboxStatus.PREPARED and a.kind == ActionKind.REVIEWER_TURN
        }
        verified: List[TaskRecord] = []
        for task in tasks:
            if (
                task.status != TaskStatus.VERIFIED
                or task.pass_rev is not None
                or task.task_id in held_ids
                or task.task_id in pending_reviewer_tasks
            ):
                continue
            if all(dep in done_ids for dep in task.depends_on):
                verified.append(task)
        return verified

    def pick_next_verified_task(self, run_id: str) -> Optional[TaskRecord]:
        verified = self.list_verified_tasks_needing_review(run_id)
        return verified[0] if verified else None

    def list_prepared_actions(self, run_id: str) -> List[OutboxRecord]:
        tasks_by_id = {t.task_id: t for t in self.store.list_tasks(run_id)}
        held_ids = self.held_task_ids(run_id)
        runnable: List[OutboxRecord] = []
        for act in self.store.list_outbox(run_id):
            if act.status != OutboxStatus.PREPARED:
                continue
            if act.task_id in held_ids:
                continue
            task = tasks_by_id.get(act.task_id)
            if task is None or task.status in (
                TaskStatus.BLOCKED_DECISION,
                TaskStatus.DONE,
                TaskStatus.REJECTED,
            ):
                continue
            if act.kind == ActionKind.WORKER_TURN and task.status != TaskStatus.READY:
                continue
            if act.kind == ActionKind.REVIEWER_TURN and task.status != TaskStatus.VERIFIED:
                continue
            runnable.append(act)
        return runnable

    def list_unknown_actions(self, run_id: str) -> List[OutboxRecord]:
        return [
            act
            for act in self.store.list_outbox(run_id)
            if act.status == OutboxStatus.DISPATCHED_UNKNOWN
        ]

    def list_held_actions(self, run_id: str) -> List[OutboxRecord]:
        return [
            act
            for act in self.store.list_outbox(run_id)
            if act.status == OutboxStatus.RECONCILE_HOLD
        ]

    def schedule_next_independent_worker(
        self,
        run_id: str,
        epoch: int,
    ) -> Optional[OutboxRecord]:
        """Schedule one worker turn for the first dependency-ready task if budget allows."""
        run = self.store.get_run(run_id)
        if run.status != RunStatus.ACTIVE:
            return None
        if run.active_writer_attempt_id is not None:
            return None
        pending_worker_tasks = {
            a.task_id
            for a in self.list_prepared_actions(run_id)
            if a.kind == ActionKind.WORKER_TURN
        }
        for task in self.list_ready_tasks(run_id):
            if task.task_id in pending_worker_tasks:
                continue
            return self.store.schedule_action(
                run_id=run_id,
                epoch=epoch,
                task_id=task.task_id,
                kind=ActionKind.WORKER_TURN,
                payload={"title": task.title},
            )
        return None
