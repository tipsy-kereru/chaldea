PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS runs (
    run_id TEXT PRIMARY KEY,
    repo_root TEXT NOT NULL,
    worktree_path TEXT NOT NULL,
    base_rev TEXT NOT NULL,
    budget_max_turns INTEGER NOT NULL CHECK (budget_max_turns >= 0),
    budget_max_usd REAL NOT NULL CHECK (budget_max_usd >= 0.0),
    turns_used INTEGER NOT NULL DEFAULT 0 CHECK (turns_used >= 0 AND turns_used <= budget_max_turns),
    cost_usd REAL NOT NULL DEFAULT 0.0 CHECK (cost_usd >= 0.0),
    status TEXT NOT NULL CHECK (status IN ('active', 'completed', 'escalated', 'cancelled', 'budgetExhausted')),
    owner_epoch INTEGER NOT NULL DEFAULT 1 CHECK (owner_epoch >= 1),
    owner_id TEXT NOT NULL,
    lease_heartbeat_at TEXT NOT NULL,
    active_writer_attempt_id INTEGER,
    active_writer_task_id INTEGER,
    completions INTEGER NOT NULL DEFAULT 0 CHECK (completions IN (0, 1)),
    orca_attached INTEGER NOT NULL DEFAULT 0 CHECK (orca_attached IN (0, 1)),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- Only coordinator handoffs have a binding. A plain resume cannot replace their policy.
CREATE TABLE IF NOT EXISTS workflow_runs (
    run_id TEXT PRIMARY KEY REFERENCES runs(run_id) ON DELETE CASCADE,
    approval_sha256 TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS run_settings (
    run_id TEXT PRIMARY KEY REFERENCES runs(run_id) ON DELETE CASCADE,
    global_root TEXT NOT NULL,
    host_root TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS tasks (
    run_id TEXT NOT NULL,
    task_id INTEGER NOT NULL CHECK (task_id >= 0),
    title TEXT NOT NULL,
    spec TEXT NOT NULL,
    allowed_paths_json TEXT NOT NULL,
    dod_commands_json TEXT NOT NULL,
    depends_on_json TEXT NOT NULL DEFAULT '[]',
    status TEXT NOT NULL CHECK (status IN ('ready', 'running', 'blockedDecision', 'verified', 'done', 'rejected')),
    review_round INTEGER NOT NULL DEFAULT 0 CHECK (review_round >= 0 AND review_round <= 3),
    consecutive_failures INTEGER NOT NULL DEFAULT 0 CHECK (consecutive_failures >= 0),
    last_failure_sig TEXT,
    reported_rev TEXT,
    verified_rev TEXT,
    pass_rev TEXT,
    worker_fallback_active INTEGER NOT NULL DEFAULT 0 CHECK (worker_fallback_active IN (0, 1)),
    reviewer_fallback_active INTEGER NOT NULL DEFAULT 0 CHECK (reviewer_fallback_active IN (0, 1)),
    pre_block_status TEXT,
    PRIMARY KEY (run_id, task_id),
    FOREIGN KEY (run_id) REFERENCES runs(run_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS processed_deliveries (
    run_id TEXT NOT NULL,
    delivery_id INTEGER NOT NULL CHECK (delivery_id >= 0),
    acked INTEGER NOT NULL DEFAULT 0 CHECK (acked IN (0, 1)),
    received_at TEXT NOT NULL,
    acked_at TEXT,
    PRIMARY KEY (run_id, delivery_id),
    FOREIGN KEY (run_id) REFERENCES runs(run_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS outbox_actions (
    run_id TEXT NOT NULL,
    action_id INTEGER NOT NULL CHECK (action_id >= 0),
    task_id INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('workerTurn', 'reviewerTurn', 'coordinatorTurn')),
    epoch INTEGER NOT NULL CHECK (epoch >= 1),
    status TEXT NOT NULL CHECK (status IN ('prepared', 'dispatchedUnknown', 'confirmed', 'reconcileHold', 'failed')),
    payload_json TEXT NOT NULL DEFAULT '{}',
    attempt_id INTEGER,
    external_session_id TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (run_id, action_id),
    FOREIGN KEY (run_id, task_id) REFERENCES tasks(run_id, task_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS attempts (
    run_id TEXT NOT NULL,
    attempt_id INTEGER NOT NULL CHECK (attempt_id >= 0),
    task_id INTEGER NOT NULL,
    action_id INTEGER NOT NULL,
    role TEXT NOT NULL,
    harness TEXT NOT NULL,
    model TEXT NOT NULL,
    effort TEXT NOT NULL,
    session_id TEXT,
    pid INTEGER,
    pid_start_time TEXT,
    status TEXT NOT NULL,
    exit_code INTEGER,
    outcome TEXT,
    report_path TEXT,
    started_at TEXT NOT NULL,
    ended_at TEXT,
    PRIMARY KEY (run_id, attempt_id),
    FOREIGN KEY (run_id, task_id) REFERENCES tasks(run_id, task_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS decisions (
    decision_id INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL,
    task_id INTEGER NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('open', 'approved', 'rejected')),
    role TEXT NOT NULL,
    requested_permission TEXT NOT NULL,
    target TEXT NOT NULL,
    reason TEXT NOT NULL,
    resolution_note TEXT,
    created_at TEXT NOT NULL,
    resolved_at TEXT,
    FOREIGN KEY (run_id, task_id) REFERENCES tasks(run_id, task_id) ON DELETE CASCADE
);

-- Mechanically enforces Runtime.lean's `decisions_consolidated`: at most one open decision per task.
CREATE UNIQUE INDEX IF NOT EXISTS idx_decisions_one_open_per_task
    ON decisions(run_id, task_id)
    WHERE status = 'open';

CREATE TABLE IF NOT EXISTS verification_contracts (
    run_id TEXT NOT NULL,
    task_id INTEGER NOT NULL,
    contract TEXT NOT NULL,
    baseline TEXT,
    binding TEXT NOT NULL,
    PRIMARY KEY (run_id,task_id),
    FOREIGN KEY (run_id,task_id) REFERENCES tasks(run_id,task_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS verification_proofs (
    run_id TEXT NOT NULL,
    task_id INTEGER NOT NULL,
    attempt_id INTEGER NOT NULL,
    revision TEXT NOT NULL,
    binding TEXT NOT NULL,
    replaced INTEGER NOT NULL,
    results TEXT NOT NULL,
    evidence_id TEXT NOT NULL,
    PRIMARY KEY (run_id,task_id,attempt_id),
    FOREIGN KEY (run_id,attempt_id) REFERENCES attempts(run_id,attempt_id) ON DELETE CASCADE
);

CREATE TRIGGER IF NOT EXISTS no_initial_verdict
BEFORE INSERT ON tasks WHEN NEW.status IN ('verified','done')
BEGIN
    SELECT RAISE(ABORT, 'New tasks have no verification evidence');
END;

CREATE TRIGGER IF NOT EXISTS require_verification_proof
BEFORE UPDATE OF status,reported_rev,verified_rev ON tasks
WHEN NEW.status IN ('verified','done') AND NOT EXISTS (
    SELECT 1 FROM verification_proofs p
    JOIN verification_contracts c USING(run_id,task_id,binding)
    WHERE p.run_id=NEW.run_id AND p.task_id=NEW.task_id
      AND p.revision=NEW.reported_rev AND p.revision=NEW.verified_rev
      AND p.attempt_id=(SELECT MAX(a.attempt_id) FROM attempts a
          WHERE a.run_id=p.run_id AND a.task_id=p.task_id AND a.role='worker')
)
BEGIN
    SELECT RAISE(ABORT, 'Missing verification proof for this candidate');
END;

CREATE TABLE IF NOT EXISTS trace_events (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL,
    actor TEXT NOT NULL,
    ev TEXT NOT NULL,
    event_json TEXT NOT NULL,
    claim_status TEXT NOT NULL,
    created_at TEXT NOT NULL,
    FOREIGN KEY (run_id) REFERENCES runs(run_id) ON DELETE CASCADE
);

-- D042: Run-owned worker/reviewer/helper session ledger for Close-on-Reconcile
-- and completion blocking. Intentionally independent of `runs` FK so both
-- interactive Orca coordinators and unattended Rust runs share one ledger.
CREATE TABLE IF NOT EXISTS owned_sessions (
    session_key TEXT PRIMARY KEY,
    run_id TEXT NOT NULL,
    task_id INTEGER NOT NULL CHECK (task_id >= 0),
    role TEXT NOT NULL CHECK (role IN ('worker', 'reviewer', 'research', 'verify', 'helper')),
    surface TEXT NOT NULL CHECK (surface IN ('orca-worker', 'orca-terminal', 'claude', 'omp', 'pid')),
    handle TEXT NOT NULL,
    pid INTEGER,
    pid_start_marker TEXT,
    keep_reason TEXT,
    state TEXT NOT NULL CHECK (state IN ('open', 'reconciled', 'closing', 'closed', 'unconfirmed')),
    registered_at TEXT NOT NULL,
    closed_at TEXT,
    close_evidence TEXT
);
CREATE INDEX IF NOT EXISTS idx_owned_sessions_run_state ON owned_sessions(run_id, state);
