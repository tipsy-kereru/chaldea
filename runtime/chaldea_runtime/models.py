"""Core data structures and enums mirroring `formal/ChaldeaFormal/Runtime.lean`."""

from __future__ import annotations

from dataclasses import dataclass, field
from enum import Enum
from typing import Any, Dict, List, Optional


class RunStatus(str, Enum):
    ACTIVE = "active"
    COMPLETED = "completed"
    ESCALATED = "escalated"
    CANCELLED = "cancelled"
    BUDGET_EXHAUSTED = "budgetExhausted"


class TaskStatus(str, Enum):
    READY = "ready"
    RUNNING = "running"
    BLOCKED_DECISION = "blockedDecision"
    VERIFIED = "verified"
    DONE = "done"
    REJECTED = "rejected"


class OutboxStatus(str, Enum):
    PREPARED = "prepared"
    DISPATCHED_UNKNOWN = "dispatchedUnknown"
    CONFIRMED = "confirmed"
    RECONCILE_HOLD = "reconcileHold"
    FAILED = "failed"


class ActionKind(str, Enum):
    WORKER_TURN = "workerTurn"
    REVIEWER_TURN = "reviewerTurn"
    COORDINATOR_TURN = "coordinatorTurn"


class DeliveryOutcome(str, Enum):
    WORKER_EXITED = "workerExited"
    DISK_VERIFIED = "diskVerified"
    REVIEWER_PASS = "reviewerPass"
    PERMISSION_DENIED = "permissionDenied"
    RATE_LIMITED = "rateLimited"


class RuntimeErrorBase(Exception):
    """Base error for Chaldea unattended runtime invariants."""


class StatePathSecurityError(RuntimeErrorBase):
    """Raised when the state DB path lies inside a worker-writable tree or is unsafe."""


class StaleEpochError(RuntimeErrorBase):
    """Raised when a manager operation uses a fenced/stale lease epoch."""


class InvariantViolationError(RuntimeErrorBase):
    """Raised when a transition violates a formal safety invariant."""


@dataclass(frozen=True)
class TaskSpec:
    task_id: int
    title: str
    spec: str
    allowed_paths: List[str]
    dod_commands: List[List[str]]
    depends_on: List[int] = field(default_factory=list)


@dataclass(frozen=True)
class RunRecord:
    run_id: str
    repo_root: str
    worktree_path: str
    base_rev: str
    budget_max_turns: int
    budget_max_usd: float
    turns_used: int
    cost_usd: float
    status: RunStatus
    owner_epoch: int
    owner_id: str
    lease_heartbeat_at: str
    active_writer_attempt_id: Optional[int]
    active_writer_task_id: Optional[int]
    completions: int
    orca_attached: bool
    created_at: str
    updated_at: str


@dataclass(frozen=True)
class TaskRecord:
    run_id: str
    task_id: int
    title: str
    spec: str
    allowed_paths: List[str]
    dod_commands: List[List[str]]
    depends_on: List[int]
    status: TaskStatus
    review_round: int
    consecutive_failures: int
    last_failure_sig: Optional[str]
    reported_rev: Optional[str]
    verified_rev: Optional[str]
    pass_rev: Optional[str]
    worker_fallback_active: bool
    reviewer_fallback_active: bool
    pre_block_status: Optional[str] = None


@dataclass(frozen=True)
class OutboxRecord:
    run_id: str
    action_id: int
    task_id: int
    kind: ActionKind
    epoch: int
    status: OutboxStatus
    payload: Dict[str, Any]
    attempt_id: Optional[int]
    external_session_id: Optional[str]
    created_at: str
    updated_at: str


@dataclass(frozen=True)
class AttemptRecord:
    run_id: str
    attempt_id: int
    task_id: int
    action_id: int
    role: str
    harness: str
    model: str
    effort: str
    session_id: Optional[str]
    pid: Optional[int]
    pid_start_time: Optional[str]
    status: str
    exit_code: Optional[int]
    outcome: Optional[str]
    report_path: Optional[str]
    started_at: str
    ended_at: Optional[str]


@dataclass(frozen=True)
class DecisionRecord:
    decision_id: int
    run_id: str
    task_id: int
    status: str
    role: str
    requested_permission: str
    target: str
    reason: str
    resolution_note: Optional[str]
    created_at: str
    resolved_at: Optional[str]
