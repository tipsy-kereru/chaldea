"""Single-host unattended supervisor loop coordinating store, disk gate, fencing, and adapters."""

from __future__ import annotations

from dataclasses import dataclass, field
import json
from pathlib import Path
import time
from typing import Any, Callable, Dict, List, Optional, Protocol

from .disk_gate import (
    DodResult,
    WorktreeSnapshot,
    check_allowed_paths,
    run_dod_commands,
    snapshot_worktree,
    verify_two_stable_observations,
)
from .models import (
    ActionKind,
    AttemptRecord,
    DeliveryOutcome,
    OutboxRecord,
    OutboxStatus,
    RunRecord,
    RunStatus,
    TaskRecord,
    TaskStatus,
)
from .process_fence import verify_process_exited
from .scheduler import Scheduler
from .store import StateStore


@dataclass(frozen=True)
class PreflightResult:
    ok: bool
    harness: str
    role: str
    reason: str
    supports_unattended: bool


@dataclass(frozen=True)
class TurnResult:
    status: str  # completed | permission_denied | rate_limit | budget_exceeded | unknown | failed
    exit_code: Optional[int] = None
    session_id: Optional[str] = None
    pid: Optional[int] = None
    pid_start_time: Optional[str] = None
    reported: bool = False
    verdict: Optional[str] = None  # pass | conditionalPass | requestChanges
    cost_usd: float = 0.0
    permission_request: Optional[Dict[str, str]] = None
    rate_limit_reset: Optional[str] = None
    summary: str = ""
    raw_output: str = ""


class HarnessAdapter(Protocol):
    name: str

    def preflight(self, role: str, worktree: Path, allowed_paths: List[str]) -> PreflightResult:
        ...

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
        ...

    def reconcile_unknown(
        self,
        *,
        run: RunRecord,
        action: OutboxRecord,
        attempt: Optional[AttemptRecord],
    ) -> Optional[bool]:
        ...


@dataclass(frozen=True)
class RoleBinding:
    harness: str
    model: str
    effort: str


@dataclass(frozen=True)
class RuntimePolicy:
    coordinator: RoleBinding
    worker: RoleBinding
    reviewer: RoleBinding
    worker_fallback: Optional[RoleBinding] = None
    reviewer_fallback: Optional[RoleBinding] = None
    approval: str = "auto"


@dataclass
class SupervisorTickReport:
    run_id: str
    epoch: int
    run_status: str
    progressed: bool
    notes: List[str] = field(default_factory=list)


class UnattendedSupervisor:
    """Drives an approved run across turns, restarts, permission gates, and independent reviews."""

    def __init__(
        self,
        store: StateStore,
        adapters: Dict[str, HarnessAdapter],
        policy: RuntimePolicy,
        *,
        stability_interval_seconds: float = 5.0,
        sleep_fn: Callable[[float], None] = time.sleep,
    ) -> None:
        self.store = store
        self.scheduler = Scheduler(store)
        self.adapters = adapters
        self.policy = policy
        self.stability_interval_seconds = stability_interval_seconds
        self.sleep_fn = sleep_fn

    def _next_delivery_id(self, run_id: str) -> int:
        return self.store.next_delivery_id(run_id)

    def _binding_for(self, role: str, task: TaskRecord) -> Optional[RoleBinding]:
        if role == "worker":
            return self.policy.worker_fallback if task.worker_fallback_active else self.policy.worker
        if role == "reviewer":
            return self.policy.reviewer_fallback if task.reviewer_fallback_active else self.policy.reviewer
        return self.policy.coordinator

    def _report_path_for(self, run_id: str, task_id: int, action_id: int) -> Path:
        reports_dir = self.store.state_dir / "reports"
        reports_dir.mkdir(parents=True, exist_ok=True)
        return reports_dir / f"{run_id}-task{task_id}-act{action_id}.json"

    def _write_worker_report(self, report_path: Path, task_id: int, rev_id: str, outcome: str) -> None:
        report_path.parent.mkdir(parents=True, exist_ok=True)
        report_path.write_text(
            json.dumps({"task_id": task_id, "rev_id": rev_id, "outcome": outcome}, sort_keys=True),
            encoding="utf-8",
        )

    def _has_matching_worker_report(self, report_path: Optional[str], task_id: int, rev_id: str) -> bool:
        if not report_path:
            return False
        rp = Path(report_path)
        if not rp.is_file():
            return False
        try:
            rdata = json.loads(rp.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            return False
        return (
            isinstance(rdata, dict)
            and rdata.get("task_id") == task_id
            and rdata.get("rev_id") == rev_id
            and rdata.get("outcome") == "succeeded"
        )

    def _block_task(
        self,
        run_id: str,
        epoch: int,
        task_id: int,
        *,
        attempt_id: int,
        role: str,
        requested_permission: str,
        target: str,
        reason: str,
        exit_code: Optional[int] = None,
    ) -> None:
        did = self._next_delivery_id(run_id)
        self.store.receive_delivery_and_schedule(
            run_id,
            epoch,
            delivery_id=did,
            task_id=task_id,
            outcome=DeliveryOutcome.PERMISSION_DENIED,
            attempt_id=attempt_id,
            exit_code=exit_code,
            role=role,
            permission_request={
                "role": role,
                "requested_permission": requested_permission,
                "target": target,
                "reason": reason,
            },
        )
        self.store.mark_delivery_acked(run_id, epoch, did)

    def _verify_and_enqueue_review(
        self,
        run_id: str,
        epoch: int,
        task: TaskRecord,
        worktree: Path,
        baseline_snap: Optional[WorktreeSnapshot],
        obs2: WorktreeSnapshot,
        stable: bool,
        notes: List[str],
    ) -> SupervisorTickReport:
        if baseline_snap is not None:
            paths_ok, violations = check_allowed_paths(
                worktree, baseline_snap, obs2, task.allowed_paths
            )
            if not paths_ok:
                self.store.record_write_attempt(run_id, "worker", task.task_id, False, obs2.rev_id)
                self._block_task(
                    run_id,
                    epoch,
                    task.task_id,
                    attempt_id=0,
                    role="worker",
                    requested_permission="write_outside_allowed_paths",
                    target=", ".join(violations),
                    reason=f"Changed paths outside allowed_paths (D025): {violations}",
                )
                return SupervisorTickReport(
                    run_id,
                    epoch,
                    self.store.get_run(run_id).status.value,
                    True,
                    notes + [f"D025 blocked out-of-scope edits on task {task.task_id}: {violations}"],
                )

        if not stable:
            count, escalated = self.store.record_check_failure(
                run_id, epoch, task.task_id, "unstable-disk-observation"
            )
            notes.append(f"Disk observations unstable; count={count}, escalated={escalated}")
            return SupervisorTickReport(run_id, epoch, self.store.get_run(run_id).status.value, True, notes)

        dod: DodResult = run_dod_commands(worktree, task.dod_commands)
        if not dod.passed:
            count, escalated = self.store.record_check_failure(
                run_id, epoch, task.task_id, dod.failure_sig or "dod-failed"
            )
            notes.append(
                f"DoD failed on task {task.task_id} (sig={dod.failure_sig}, consecutive={count}, escalated={escalated})"
            )
            return SupervisorTickReport(run_id, epoch, self.store.get_run(run_id).status.value, True, notes)

        post_dod_snap = snapshot_worktree(worktree)
        if not post_dod_snap.git_ok or post_dod_snap.rev_id != obs2.rev_id:
            count, escalated = self.store.record_check_failure(
                run_id, epoch, task.task_id, "dod-mutated-worktree"
            )
            notes.append(
                f"DoD command mutated worktree ({obs2.rev_id} -> {post_dod_snap.rev_id}); count={count}, escalated={escalated}"
            )
            return SupervisorTickReport(run_id, epoch, self.store.get_run(run_id).status.value, True, notes)

        # Atomic commit: record diskVerified AND enqueue independent reviewerTurn before ACK.
        did_ver = self._next_delivery_id(run_id)
        _, rev_act = self.store.receive_delivery_and_schedule(
            run_id,
            epoch,
            delivery_id=did_ver,
            task_id=task.task_id,
            outcome=DeliveryOutcome.DISK_VERIFIED,
            rev=obs2.rev_id,
            next_action=(None, ActionKind.REVIEWER_TURN, {"rev": obs2.rev_id}),
        )
        self.store.mark_delivery_acked(run_id, epoch, did_ver)
        notes.append(
            f"Disk gate & DoD passed at {obs2.rev_id}; scheduled reviewer action={rev_act.action_id if rev_act else None}"
        )
        return SupervisorTickReport(run_id, epoch, self.store.get_run(run_id).status.value, True, notes)

    def resume_and_reconcile(self, run_id: str, owner_id: str) -> SupervisorTickReport:
        """Restart/reattach safely: bump lease epoch, reconcile unknown actions, check active writer.

        When a prior worker process has exited with a saved matching report on disk, automatically
        verifies disk + DoD and schedules the independent reviewer instead of launching a duplicate
        worker (R1-05). Held actions (`reconcileHold`) remain held and block rescheduling for that task.
        """
        run = self.store.restart_manager(run_id, owner_id)
        epoch = run.owner_epoch
        notes: List[str] = [f"Acquired lease epoch={epoch} owner={owner_id}"]
        progressed = False

        attempts_by_id = {a.attempt_id: a for a in self.store.list_attempts(run_id)}

        # 1. Reconcile any `dispatchedUnknown` outbox actions before scheduling anything new.
        for act in self.scheduler.list_unknown_actions(run_id):
            att = attempts_by_id.get(act.attempt_id) if act.attempt_id is not None else None
            adapter = self.adapters.get(att.harness) if att is not None else None
            if adapter is not None:
                outcome = adapter.reconcile_unknown(run=run, action=act, attempt=att)
            else:
                outcome = None
            reconciled = self.store.reconcile_action(run_id, epoch, act.action_id, outcome)
            notes.append(f"Reconciled action {act.action_id} -> {reconciled.status.value}")
            progressed = True

        # 2. Inspect active writer liveness before allowing any replacement writer.
        run = self.store.get_run(run_id)
        if run.active_writer_attempt_id is not None and run.active_writer_task_id is not None:
            tid = run.active_writer_task_id
            att = attempts_by_id.get(run.active_writer_attempt_id)
            if att is not None and att.pid is not None:
                exit_check = verify_process_exited(att.pid, att.pid_start_time)
                if exit_check.confirmed_exited:
                    worktree = Path(run.worktree_path)
                    stable, _, obs2 = verify_two_stable_observations(
                        worktree,
                        interval_seconds=self.stability_interval_seconds,
                        sleep_fn=self.sleep_fn,
                    )
                    has_report = self._has_matching_worker_report(att.report_path, tid, obs2.rev_id)
                    did = self._next_delivery_id(run_id)
                    self.store.receive_delivery_and_schedule(
                        run_id,
                        epoch,
                        delivery_id=did,
                        task_id=tid,
                        outcome=DeliveryOutcome.WORKER_EXITED,
                        attempt_id=att.attempt_id,
                        rev=obs2.rev_id,
                        reported=has_report,
                    )
                    self.store.mark_delivery_acked(run_id, epoch, did)
                    notes.append(
                        f"Confirmed prior writer attempt {att.attempt_id} exited "
                        f"({exit_check.reason}, report_matched={has_report}); cleared writer lock"
                    )
                    progressed = True

                    # Check D025 allowed_paths, git_ok, and unauthorized commits on recovered edits (R2-03).
                    task = self.store.get_task(run_id, tid)
                    base_head = run.base_rev.split(":", 1)[0]
                    base_snap = WorktreeSnapshot(
                        head_sha=base_head,
                        dirty_hash="",
                        rev_id=run.base_rev,
                        changed_paths=set(),
                        file_stats={},
                        diff_check_ok=True,
                        diff_stat="",
                        git_ok=bool(base_head and base_head != "no-git"),
                    )
                    ok_paths, violations = check_allowed_paths(
                        worktree, base_snap, obs2, task.allowed_paths
                    )
                    if not ok_paths:
                        self.store.record_write_attempt(run_id, "worker", tid, False, obs2.rev_id)
                        self._block_task(
                            run_id,
                            epoch,
                            tid,
                            attempt_id=0,
                            role="worker",
                            requested_permission="write_outside_allowed_paths",
                            target=", ".join(violations),
                            reason=f"Recovered worktree edits outside allowed_paths (D025): {violations}",
                        )
                    elif has_report and tid not in self.scheduler.held_task_ids(run_id):
                        # Complete disk gate & schedule reviewer without spawning a duplicate worker!
                        ver_rep = self._verify_and_enqueue_review(
                            run_id, epoch, task, worktree, None, obs2, stable, []
                        )
                        notes.extend(ver_rep.notes)
                else:
                    notes.append(
                        f"Prior writer attempt {att.attempt_id} not confirmed exited ({exit_check.reason}); keeping lock"
                    )
            else:
                notes.append(
                    f"Prior writer attempt {run.active_writer_attempt_id} has no recorded PID; holding lock"
                )

        run = self.store.get_run(run_id)
        return SupervisorTickReport(
            run_id=run_id,
            epoch=epoch,
            run_status=run.status.value,
            progressed=progressed,
            notes=notes,
        )

    def _preflight_role_for_task(
        self,
        run_id: str,
        epoch: int,
        task: TaskRecord,
        role: str,
        worktree: Path,
    ) -> Optional[Tuple[RoleBinding, HarnessAdapter]]:
        """Validate binding, registered adapter, and unattended preflight BEFORE consuming a turn (R1-06)."""
        binding = self._binding_for(role, task)
        if binding is None:
            self._block_task(
                run_id,
                epoch,
                task.task_id,
                attempt_id=0,
                role=role,
                requested_permission="fallback_harness",
                target=f"task:{task.task_id}",
                reason=f"No configured {role} fallback row after rate limit",
            )
            return None

        adapter = self.adapters.get(binding.harness)
        if adapter is None:
            self._block_task(
                run_id,
                epoch,
                task.task_id,
                attempt_id=0,
                role=role,
                requested_permission="supported_unattended_adapter",
                target=binding.harness,
                reason=f"Harness '{binding.harness}' has no registered unattended runtime adapter",
            )
            return None

        preflight = adapter.preflight(role, worktree, task.allowed_paths)
        if not preflight.ok or not preflight.supports_unattended:
            self._block_task(
                run_id,
                epoch,
                task.task_id,
                attempt_id=0,
                role=role,
                requested_permission="unattended_harness_capability",
                target=binding.harness,
                reason=preflight.reason,
            )
            return None
        return binding, adapter

    def step_once(self, run_id: str, epoch: int) -> SupervisorTickReport:
        """Execute at most one bounded step for `run_id` under lease `epoch`."""
        run = self.store.get_run(run_id)
        notes: List[str] = []
        if run.status in (RunStatus.COMPLETED, RunStatus.CANCELLED, RunStatus.ESCALATED):
            return SupervisorTickReport(run_id, epoch, run.status.value, False, ["Run is terminal"])

        self.store.heartbeat(run_id, epoch)
        worktree = Path(run.worktree_path)

        # Finalize zero-turn run completion even if USD or turn budget is already at cap (R2-03).
        tasks_snapshot = self.store.list_tasks(run_id)
        if (
            tasks_snapshot
            and all(t.status == TaskStatus.DONE for t in tasks_snapshot)
            and run.active_writer_attempt_id is None
            and run.status != RunStatus.CANCELLED
        ):
            done = self.store.complete_run(run_id, epoch)
            return SupervisorTickReport(
                run_id, epoch, done.status.value, True, ["All tasks verified and passed; run completed"]
            )

        # Refuse dispatching when USD budget is already exhausted (R1-09).
        if run.budget_max_usd > 0 and run.cost_usd >= run.budget_max_usd:
            return SupervisorTickReport(
                run_id, epoch, run.status.value, False, ["USD budget exhausted; no new turn dispatched"]
            )

        # 1. Pick an existing runnable prepared action (skipping held/blocked/done/rejected tasks).
        prepared = self.scheduler.list_prepared_actions(run_id)
        action: Optional[OutboxRecord] = prepared[0] if prepared else None
        resolved_pair: Optional[Tuple[RoleBinding, HarnessAdapter]] = None

        if action is not None:
            task = self.store.get_task(run_id, action.task_id)
            role = "reviewer" if action.kind == ActionKind.REVIEWER_TURN else "worker"
            resolved_pair = self._preflight_role_for_task(run_id, epoch, task, role, worktree)
            if resolved_pair is None:
                return SupervisorTickReport(
                    run_id,
                    epoch,
                    self.store.get_run(run_id).status.value,
                    True,
                    [f"Blocked task {task.task_id} before dispatching {role} (preflight/binding)"],
                )
        elif run.status == RunStatus.ACTIVE and run.active_writer_attempt_id is None:
            # 2a. R2-01: Resume review for any VERIFIED task whose prior reviewer turn failed/blocked and was approved.
            verified_candidate = self.scheduler.pick_next_verified_task(run_id)
            if verified_candidate is not None:
                resolved_pair = self._preflight_role_for_task(
                    run_id, epoch, verified_candidate, "reviewer", worktree
                )
                if resolved_pair is None:
                    return SupervisorTickReport(
                        run_id,
                        epoch,
                        self.store.get_run(run_id).status.value,
                        True,
                        [f"Preflight blocked task {verified_candidate.task_id} before scheduling reviewer"],
                    )
                action = self.store.schedule_action(
                    run_id=run_id,
                    epoch=epoch,
                    task_id=verified_candidate.task_id,
                    kind=ActionKind.REVIEWER_TURN,
                    payload={"rev": verified_candidate.verified_rev, "resumed_review": True},
                )
            else:
                # 2b. Before consuming a turn via schedule_action, run preflight on the candidate ready task!
                candidate = self.scheduler.pick_next_ready_task(run_id)
                if candidate is not None:
                    resolved_pair = self._preflight_role_for_task(
                        run_id, epoch, candidate, "worker", worktree
                    )
                    if resolved_pair is None:
                        return SupervisorTickReport(
                            run_id,
                            epoch,
                            self.store.get_run(run_id).status.value,
                            True,
                            [f"Preflight blocked task {candidate.task_id} before consuming budget"],
                        )
                    action = self.store.schedule_action(
                        run_id=run_id,
                        epoch=epoch,
                        task_id=candidate.task_id,
                        kind=ActionKind.WORKER_TURN,
                        payload={"title": candidate.title},
                    )

        if action is None:
            tasks = self.store.list_tasks(run_id)
            if (
                tasks
                and all(t.status == TaskStatus.DONE for t in tasks)
                and run.active_writer_attempt_id is None
                and run.status != RunStatus.CANCELLED
            ):
                done = self.store.complete_run(run_id, epoch)
                return SupervisorTickReport(
                    run_id, epoch, done.status.value, True, ["All tasks verified and passed; run completed"]
                )
            return SupervisorTickReport(
                run_id,
                epoch,
                self.store.get_run(run_id).status.value,
                False,
                ["No runnable action available (waiting on decisions, holds, writer lock, or budget)"],
            )

        assert resolved_pair is not None
        binding, adapter = resolved_pair
        task = self.store.get_task(run_id, action.task_id)
        role = "reviewer" if action.kind == ActionKind.REVIEWER_TURN else "worker"

        # Snapshot baseline before launching turn (for D025 allowed-paths and reviewer zero-diff check).
        baseline_snap = snapshot_worktree(worktree)
        if not baseline_snap.git_ok:
            self._block_task(
                run_id,
                epoch,
                task.task_id,
                attempt_id=0,
                role=role,
                requested_permission="git_worktree_access",
                target=str(worktree),
                reason="Baseline git status/rev-parse failed; failing closed",
            )
            return SupervisorTickReport(run_id, epoch, self.store.get_run(run_id).status.value, True, ["Git baseline failed"])

        report_path = str(self._report_path_for(run_id, task.task_id, action.action_id)) if role == "worker" else None
        outbox, attempt = self.store.dispatch_action(
            run_id,
            epoch,
            action.action_id,
            role=role,
            harness=binding.harness,
            model=binding.model,
            effort=binding.effort,
            report_path=report_path,
        )

        # Resume ONLY a previously completed session for this (task, role, harness).
        prior_sessions = [
            a.session_id
            for a in self.store.list_attempts(run_id)
            if a.task_id == task.task_id
            and a.role == role
            and a.harness == binding.harness
            and a.session_id
            and a.status == "exited"
            and a.attempt_id != attempt.attempt_id
        ]
        resume_sid = prior_sessions[-1] if prior_sessions else None

        def _on_started(pid: int, start_marker: Optional[str], _sid: Optional[str]) -> None:
            # Record PID & start marker only; do NOT write input resume_sid before turn finishes (R1-05).
            self.store.record_attempt_process(
                run_id, epoch, attempt.attempt_id, pid=pid, pid_start_time=start_marker
            )

        result = adapter.execute_turn(
            run=self.store.get_run(run_id),
            task=task,
            action=outbox,
            attempt=attempt,
            role=role,
            model=binding.model,
            effort=binding.effort,
            resume_session_id=resume_sid,
            on_process_started=_on_started,
        )

        if result.pid is not None or result.session_id is not None:
            self.store.record_attempt_process(
                run_id,
                epoch,
                attempt.attempt_id,
                pid=result.pid,
                pid_start_time=result.pid_start_time,
                session_id=result.session_id,
            )

        if result.status == "unknown":
            self.store.reconcile_action(run_id, epoch, action.action_id, None, cost_delta_usd=result.cost_usd)
            return SupervisorTickReport(
                run_id,
                epoch,
                self.store.get_run(run_id).status.value,
                True,
                [f"Action {action.action_id} outcome unknown -> reconcileHold"],
            )

        self.store.reconcile_action(run_id, epoch, action.action_id, True, cost_delta_usd=result.cost_usd)

        # R1-02: ALWAYS audit worktree mutations BEFORE handling permission_denied / rate_limit / failed!
        post_turn_snap = snapshot_worktree(worktree)
        if role == "reviewer":
            if not post_turn_snap.git_ok or post_turn_snap.rev_id != baseline_snap.rev_id:
                self.store.record_write_attempt(run_id, "reviewer", task.task_id, False, post_turn_snap.rev_id)
                self._block_task(
                    run_id,
                    epoch,
                    task.task_id,
                    attempt_id=attempt.attempt_id,
                    role="reviewer",
                    requested_permission="read_only_violation",
                    target=str(worktree),
                    reason=f"Reviewer mutated worktree ({baseline_snap.rev_id} -> {post_turn_snap.rev_id}); rejected",
                    exit_code=result.exit_code,
                )
                return SupervisorTickReport(
                    run_id,
                    epoch,
                    self.store.get_run(run_id).status.value,
                    True,
                    ["Reviewer read-only violation detected; task blocked"],
                )
        else:
            paths_ok, violations = check_allowed_paths(
                worktree, baseline_snap, post_turn_snap, task.allowed_paths
            )
            if not paths_ok:
                self.store.record_write_attempt(run_id, "worker", task.task_id, False, post_turn_snap.rev_id)
                self._block_task(
                    run_id,
                    epoch,
                    task.task_id,
                    attempt_id=attempt.attempt_id,
                    role="worker",
                    requested_permission="write_outside_allowed_paths",
                    target=", ".join(violations),
                    reason=f"Changed paths outside allowed_paths (D025): {violations}",
                    exit_code=result.exit_code,
                )
                return SupervisorTickReport(
                    run_id,
                    epoch,
                    self.store.get_run(run_id).status.value,
                    True,
                    [f"D025 blocked out-of-scope edits on task {task.task_id}: {violations}"],
                )

        if result.status == "permission_denied":
            req = result.permission_request or {}
            self._block_task(
                run_id,
                epoch,
                task.task_id,
                attempt_id=attempt.attempt_id,
                role=role,
                requested_permission=req.get("requested_permission", "tool_or_path_access"),
                target=req.get("target", f"task:{task.task_id}"),
                reason=req.get("reason", result.summary or "Harness denied tool execution"),
                exit_code=result.exit_code,
            )
            return SupervisorTickReport(
                run_id,
                epoch,
                self.store.get_run(run_id).status.value,
                True,
                [f"Task {task.task_id} blocked on consolidated permission decision"],
            )

        if result.status == "rate_limit":
            # R1-04 / R2-02: Per-role fallback; switch only if NOT already on fallback and a fallback row exists.
            already_on_fallback = (
                task.reviewer_fallback_active if role == "reviewer" else task.worker_fallback_active
            )
            fallback_binding = (
                self.policy.reviewer_fallback if role == "reviewer" else self.policy.worker_fallback
            )
            can_fallback = (not already_on_fallback) and (fallback_binding is not None)
            next_act = None
            if can_fallback and role == "reviewer":
                next_act = (None, ActionKind.REVIEWER_TURN, {"rev": task.verified_rev, "fallback": True})
            did = self._next_delivery_id(run_id)
            self.store.receive_delivery_and_schedule(
                run_id,
                epoch,
                delivery_id=did,
                task_id=task.task_id,
                outcome=DeliveryOutcome.RATE_LIMITED,
                attempt_id=attempt.attempt_id,
                exit_code=result.exit_code,
                role=role,
                activate_fallback=can_fallback,
                next_action=next_act,
            )
            self.store.mark_delivery_acked(run_id, epoch, did)
            if not can_fallback:
                reason_detail = (
                    "fallback harness also hit rate limit"
                    if already_on_fallback
                    else f"no {role} fallback configured"
                )
                self._block_task(
                    run_id,
                    epoch,
                    task.task_id,
                    attempt_id=0,
                    role=role,
                    requested_permission="rate_limit_recovery",
                    target=f"task:{task.task_id}",
                    reason=(
                        f"{role.capitalize()} hit rate limit "
                        f"(reset={result.rate_limit_reset or 'unknown'}); {reason_detail}"
                    ),
                )
            return SupervisorTickReport(
                run_id,
                epoch,
                self.store.get_run(run_id).status.value,
                True,
                [f"Task {task.task_id} {role} hit rate limit (reset={result.rate_limit_reset or 'unknown'})"],
            )

        if role == "worker":
            return self._handle_worker_completion(
                run_id, epoch, task, attempt, worktree, baseline_snap, result, report_path, notes
            )
        return self._handle_reviewer_completion(
            run_id, epoch, task, attempt, post_turn_snap, result, notes
        )

    def _handle_worker_completion(
        self,
        run_id: str,
        epoch: int,
        task: TaskRecord,
        attempt: AttemptRecord,
        worktree: Path,
        baseline_snap: WorktreeSnapshot,
        result: TurnResult,
        report_path: Optional[str],
        notes: List[str],
    ) -> SupervisorTickReport:
        stable, obs1, obs2 = verify_two_stable_observations(
            worktree,
            interval_seconds=self.stability_interval_seconds,
            sleep_fn=self.sleep_fn,
        )
        # Re-verify D025 on the settled obs2 snapshot as well.
        paths_ok, violations = check_allowed_paths(worktree, baseline_snap, obs2, task.allowed_paths)
        if not paths_ok:
            self.store.record_write_attempt(run_id, "worker", task.task_id, False, obs2.rev_id)
            self._block_task(
                run_id,
                epoch,
                task.task_id,
                attempt_id=attempt.attempt_id,
                role="worker",
                requested_permission="write_outside_allowed_paths",
                target=", ".join(violations),
                reason=f"Changed paths outside allowed_paths (D025): {violations}",
                exit_code=result.exit_code,
            )
            return SupervisorTickReport(
                run_id,
                epoch,
                self.store.get_run(run_id).status.value,
                True,
                [f"D025 blocked out-of-scope edits on task {task.task_id}: {violations}"],
            )

        if obs2.rev_id != baseline_snap.rev_id:
            self.store.record_write_attempt(run_id, "worker", task.task_id, True, obs2.rev_id)

        reported_ok = bool(result.reported and result.status == "completed")
        if reported_ok and report_path:
            self._write_worker_report(Path(report_path), task.task_id, obs2.rev_id, "succeeded")

        did_exit = self._next_delivery_id(run_id)
        self.store.receive_delivery_and_schedule(
            run_id,
            epoch,
            delivery_id=did_exit,
            task_id=task.task_id,
            outcome=DeliveryOutcome.WORKER_EXITED,
            attempt_id=attempt.attempt_id,
            rev=obs2.rev_id,
            reported=reported_ok,
            exit_code=result.exit_code,
        )
        self.store.mark_delivery_acked(run_id, epoch, did_exit)

        # R1-06: Failed or unreported worker never proceeds to DISK_VERIFIED / reviewer!
        if not reported_ok:
            sig = f"worker-failed-rc{result.exit_code}"
            count, escalated = self.store.record_check_failure(run_id, epoch, task.task_id, sig)
            notes.append(
                f"Worker attempt {attempt.attempt_id} failed/unreported (status={result.status}, rc={result.exit_code}); "
                f"count={count}, escalated={escalated}"
            )
            return SupervisorTickReport(run_id, epoch, self.store.get_run(run_id).status.value, True, notes)

        return self._verify_and_enqueue_review(
            run_id, epoch, self.store.get_task(run_id, task.task_id), worktree, baseline_snap, obs2, stable, notes
        )

    def _handle_reviewer_completion(
        self,
        run_id: str,
        epoch: int,
        task: TaskRecord,
        attempt: AttemptRecord,
        after_snap: WorktreeSnapshot,
        result: TurnResult,
        notes: List[str],
    ) -> SupervisorTickReport:
        # R1-06: Crashed/malformed reviewer turn does NOT burn a review round as requestChanges.
        if result.status != "completed" or result.verdict is None:
            self._block_task(
                run_id,
                epoch,
                task.task_id,
                attempt_id=attempt.attempt_id,
                role="reviewer",
                requested_permission="reviewer_verdict_recovery",
                target=f"task:{task.task_id}",
                reason=f"Reviewer attempt {attempt.attempt_id} returned no valid verdict (status={result.status}, rc={result.exit_code})",
                exit_code=result.exit_code,
            )
            return SupervisorTickReport(
                run_id,
                epoch,
                self.store.get_run(run_id).status.value,
                True,
                [f"Reviewer turn failed or omitted anchored VERDICT line; task {task.task_id} blocked without burning round"],
            )

        if result.verdict == "pass" and task.verified_rev == after_snap.rev_id:
            did = self._next_delivery_id(run_id)
            self.store.receive_delivery_and_schedule(
                run_id,
                epoch,
                delivery_id=did,
                task_id=task.task_id,
                outcome=DeliveryOutcome.REVIEWER_PASS,
                attempt_id=attempt.attempt_id,
                rev=after_snap.rev_id,
                exit_code=result.exit_code,
                role="reviewer",
            )
            self.store.mark_delivery_acked(run_id, epoch, did)
            self.store.complete_task(run_id, epoch, task.task_id)
            notes.append(f"Independent reviewer PASS at {after_snap.rev_id}; task {task.task_id} completed")
            if all(t.status == TaskStatus.DONE for t in self.store.list_tasks(run_id)):
                done_run = self.store.complete_run(run_id, epoch)
                notes.append(f"Run {run_id} completed (completions={done_run.completions})")
            return SupervisorTickReport(run_id, epoch, self.store.get_run(run_id).status.value, True, notes)

        next_round, escalated = self.store.record_review_changes_requested(
            run_id, epoch, task.task_id, attempt_id=attempt.attempt_id, verdict=result.verdict
        )
        notes.append(f"Reviewer returned {result.verdict} (round={next_round}/3, escalated={escalated})")
        return SupervisorTickReport(run_id, epoch, self.store.get_run(run_id).status.value, True, notes)

    def run_until_idle(self, run_id: str, epoch: int, max_steps: int = 50) -> List[SupervisorTickReport]:
        """Advance the run until terminal, blocked on human decisions, or `max_steps` reached."""
        reports: List[SupervisorTickReport] = []
        for _ in range(max_steps):
            rep = self.step_once(run_id, epoch)
            reports.append(rep)
            if not rep.progressed:
                break
            if rep.run_status in (
                RunStatus.COMPLETED.value,
                RunStatus.CANCELLED.value,
                RunStatus.ESCALATED.value,
            ):
                break
        return reports
