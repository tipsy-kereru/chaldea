//! Runtime records and wire values shared by SQLite, the CLI and the Lean checker.
use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

macro_rules! wire_enum {
    ($name:ident { $($variant:ident => $wire:literal),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $(#[serde(rename = $wire)] $variant),+
        }

        impl $name {
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $wire),+ }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl FromSql for $name {
            fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
                match value.as_str()? {
                    $($wire => Ok(Self::$variant),)+
                    other => Err(FromSqlError::Other(format!("Invalid {}: {other}", stringify!($name)).into())),
                }
            }
        }

        impl ToSql for $name {
            fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
                Ok(ToSqlOutput::from(self.as_str()))
            }
        }
    };
}

wire_enum!(RunStatus {
    Active => "active", Completed => "completed", Escalated => "escalated",
    Cancelled => "cancelled", BudgetExhausted => "budgetExhausted",
});
wire_enum!(TaskStatus {
    Ready => "ready", Running => "running", BlockedDecision => "blockedDecision",
    Verified => "verified", Done => "done", Rejected => "rejected",
});
wire_enum!(OutboxStatus {
    Prepared => "prepared", DispatchedUnknown => "dispatchedUnknown", Confirmed => "confirmed",
    ReconcileHold => "reconcileHold", Failed => "failed",
});
wire_enum!(ActionKind {
    WorkerTurn => "workerTurn", ReviewerTurn => "reviewerTurn", CoordinatorTurn => "coordinatorTurn",
});
wire_enum!(DeliveryOutcome {
    WorkerExited => "workerExited", DiskVerified => "diskVerified", ReviewerPass => "reviewerPass",
    PermissionDenied => "permissionDenied", RateLimited => "rateLimited",
});

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct StatePathSecurityError(pub String);

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct StaleEpochError(pub String);

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct InvariantViolationError(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskSpec {
    pub task_id: i64,
    pub title: String,
    pub spec: String,
    pub allowed_paths: Vec<String>,
    pub dod_commands: Vec<Vec<String>>,
    #[serde(
        default,
        deserialize_with = "present_contract",
        skip_serializing_if = "Option::is_none"
    )]
    pub verification: Option<crate::verification::Contract>,
    #[serde(default)]
    pub depends_on: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunRecord {
    pub run_id: String,
    pub repo_root: String,
    pub worktree_path: String,
    pub base_rev: String,
    pub budget_max_turns: i64,
    pub budget_max_usd: f64,
    pub turns_used: i64,
    pub cost_usd: f64,
    pub status: RunStatus,
    pub owner_epoch: i64,
    pub owner_id: String,
    pub lease_heartbeat_at: String,
    pub active_writer_attempt_id: Option<i64>,
    pub active_writer_task_id: Option<i64>,
    pub completions: i64,
    pub orca_attached: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRecord {
    pub run_id: String,
    pub task_id: i64,
    pub title: String,
    pub spec: String,
    pub allowed_paths: Vec<String>,
    pub dod_commands: Vec<Vec<String>>,
    pub depends_on: Vec<i64>,
    pub status: TaskStatus,
    pub review_round: i64,
    pub consecutive_failures: i64,
    pub last_failure_sig: Option<String>,
    pub reported_rev: Option<String>,
    pub verified_rev: Option<String>,
    pub pass_rev: Option<String>,
    pub worker_fallback_active: bool,
    pub reviewer_fallback_active: bool,
    pub pre_block_status: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutboxRecord {
    pub run_id: String,
    pub action_id: i64,
    pub task_id: i64,
    pub kind: ActionKind,
    pub epoch: i64,
    pub status: OutboxStatus,
    pub payload: Value,
    pub attempt_id: Option<i64>,
    pub external_session_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttemptRecord {
    pub run_id: String,
    pub attempt_id: i64,
    pub task_id: i64,
    pub action_id: i64,
    pub role: String,
    pub harness: String,
    pub model: String,
    pub effort: String,
    pub session_id: Option<String>,
    pub pid: Option<u32>,
    pub pid_start_time: Option<String>,
    pub status: String,
    pub exit_code: Option<i64>,
    pub outcome: Option<String>,
    pub report_path: Option<String>,
    pub started_at: String,
    pub ended_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionRecord {
    pub decision_id: i64,
    pub run_id: String,
    pub task_id: i64,
    pub status: String,
    pub role: String,
    pub requested_permission: String,
    pub target: String,
    pub reason: String,
    pub resolution_note: Option<String>,
    pub created_at: String,
    pub resolved_at: Option<String>,
}

fn present_contract<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<crate::verification::Contract>, D::Error> {
    crate::verification::Contract::deserialize(d).map(Some)
}

/// Keyword-only delivery fields; defaults match a worker notification.
#[derive(Debug)]
pub struct DeliveryOptions<'a> {
    pub attempt_id: Option<i64>,
    pub rev: Option<&'a str>,
    /// Git tree of the content at `rev`, recorded with a reviewer PASS.
    pub pass_tree: Option<&'a str>,
    pub reported: bool,
    pub exit_code: Option<i64>,
    pub role: &'a str,
    pub activate_fallback: bool,
    pub rate_wake_at: Option<&'a str>,
    pub permission_request: Option<Value>,
    pub next_action: Option<(Option<i64>, ActionKind, Option<Value>)>,
}

impl Default for DeliveryOptions<'_> {
    fn default() -> Self {
        Self {
            attempt_id: None,
            rev: None,
            pass_tree: None,
            reported: false,
            exit_code: None,
            role: "worker",
            activate_fallback: true,
            rate_wake_at: None,
            permission_request: None,
            next_action: None,
        }
    }
}
