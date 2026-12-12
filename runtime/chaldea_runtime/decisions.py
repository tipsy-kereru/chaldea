"""Consolidated decision-queue view (Issue #9 / Capy Captain-inspired single inbox)."""

from __future__ import annotations

from typing import Any, Dict, List

from .models import DecisionRecord, TaskStatus
from .store import StateStore


def build_decision_summary(store: StateStore, run_id: str) -> Dict[str, Any]:
    """Return a single consolidated snapshot of pending decisions and independent task progress."""
    run = store.get_run(run_id)
    tasks = store.list_tasks(run_id)
    open_decisions = store.list_decisions(run_id, open_only=True)
    task_by_id = {t.task_id: t for t in tasks}

    items: List[Dict[str, Any]] = []
    for dec in open_decisions:
        task = task_by_id.get(dec.task_id)
        items.append(
            {
                "decision_id": dec.decision_id,
                "task_id": dec.task_id,
                "task_title": task.title if task else f"task-{dec.task_id}",
                "requester_role": dec.role,
                "requested_permission": dec.requested_permission,
                "target": dec.target,
                "reason": dec.reason,
                "created_at": dec.created_at,
            }
        )

    independent_active = [
        {"task_id": t.task_id, "title": t.title, "status": t.status.value}
        for t in tasks
        if t.status in (TaskStatus.READY, TaskStatus.RUNNING, TaskStatus.VERIFIED)
    ]
    completed = [
        {"task_id": t.task_id, "title": t.title}
        for t in tasks
        if t.status == TaskStatus.DONE
    ]

    return {
        "run_id": run.run_id,
        "run_status": run.status.value,
        "owner_epoch": run.owner_epoch,
        "open_decisions": items,
        "independent_active_tasks": independent_active,
        "completed_tasks": completed,
    }


def format_decision_table(summary: Dict[str, Any]) -> str:
    """Format pending decisions for terminal or Orca observation without scanning every session."""
    lines = [
        f"Run: {summary['run_id']} | status={summary['run_status']} | epoch={summary['owner_epoch']}"
    ]
    decisions = summary["open_decisions"]
    if not decisions:
        lines.append("Pending decisions: 0")
    else:
        lines.append(f"Pending decisions: {len(decisions)}")
        for d in decisions:
            lines.append(
                f"  - [decision #{d['decision_id']}] task {d['task_id']} ({d['task_title']}) "
                f"| requester={d['requester_role']} | permission={d['requested_permission']} "
                f"| target={d['target']} | reason={d['reason']}"
            )
    if summary["independent_active_tasks"]:
        active_desc = ", ".join(
            f"{t['task_id']}:{t['status']}" for t in summary["independent_active_tasks"]
        )
        lines.append(f"Independent tasks continuing: {active_desc}")
    return "\n".join(lines)
