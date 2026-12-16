//! Role-bound, non-interactive harnesses. A started turn is never silently retried.

pub mod agy;
mod child;
pub mod claude;
pub mod codex;
mod omp;
mod omp_command;
pub(crate) use omp_command::validate_binding as validate_omp_binding;
pub mod policy_parser;
pub mod preflight;
mod stream;
mod turn;

use crate::models::{AttemptRecord, OutboxRecord, RunRecord, TaskRecord};
use crate::process_fence::is_pid_alive;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

pub use child::Captured;
pub use policy_parser::{parse_harness_policy, PolicyParseError};
pub use preflight::{
    probe_agy_capabilities, probe_claude_capabilities, probe_codex_capabilities,
    probe_omp_capabilities, resolve_binary, run_capture,
};
pub use stream::ParsedTurn;
pub use turn::build_role_prompt;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PreflightResult {
    pub ok: bool,
    pub harness: String,
    pub role: String,
    pub reason: String,
    pub supports_unattended: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TurnResult {
    pub status: String,
    pub exit_code: Option<i64>,
    pub session_id: Option<String>,
    pub pid: Option<u32>,
    pub pid_start_time: Option<String>,
    pub reported: bool,
    pub verdict: Option<String>,
    #[serde(default)]
    pub findings: Vec<crate::rework::Finding>,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub observed_cost_usd: Option<f64>,
    pub cost_usd: f64,
    pub permission_request: Option<Value>,
    pub rate_limit_reset: Option<String>,
    pub summary: String,
    pub raw_output: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleBinding {
    pub harness: String,
    pub model: String,
    pub effort: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimePolicy {
    pub coordinator: RoleBinding,
    pub worker: RoleBinding,
    pub reviewer: RoleBinding,
    pub worker_fallback: Option<RoleBinding>,
    pub reviewer_fallback: Option<RoleBinding>,
    pub approval: String,
}

impl Default for RuntimePolicy {
    fn default() -> Self {
        Self {
            coordinator: RoleBinding::default(),
            worker: RoleBinding::default(),
            reviewer: RoleBinding::default(),
            worker_fallback: None,
            reviewer_fallback: None,
            approval: "ask".into(),
        }
    }
}

#[derive(Clone, Copy)]
pub struct TurnRequest<'a> {
    pub run: &'a RunRecord,
    pub task: &'a TaskRecord,
    pub action: &'a OutboxRecord,
    pub attempt: &'a AttemptRecord,
    pub role: &'a str,
    pub model: &'a str,
    pub effort: &'a str,
    pub resume_session_id: Option<&'a str>,
    pub assignment: Option<&'a str>,
}

pub type ProcessStarted<'a> = dyn FnMut(u32, Option<&str>, Option<&str>) -> Result<()> + 'a;

pub trait HarnessAdapter {
    fn name(&self) -> &str;
    fn preflight(&self, role: &str, worktree: &Path, allowed_paths: &[String]) -> PreflightResult;
    fn execute_turn(
        &mut self,
        request: TurnRequest<'_>,
        on_process_started: Option<&mut ProcessStarted<'_>>,
    ) -> Result<TurnResult>;

    // An opaque adapter may send as soon as execute_turn is entered. Native
    // adapters instead fence the OS spawn and stdin handoff separately.
    fn execute_supervised(
        &mut self,
        request: TurnRequest<'_>,
        store: &crate::store::StateStore,
        started: &mut ProcessStarted<'_>,
    ) -> Result<TurnResult> {
        store.launch(request.attempt, request.run.owner_epoch, || {
            Ok(((), None, None))
        })?;
        self.execute_turn(request, Some(started))
    }

    fn reconcile_unknown(
        &self,
        run: &RunRecord,
        _action: &OutboxRecord,
        attempt: Option<&AttemptRecord>,
    ) -> Option<bool> {
        let Some(attempt) = attempt else {
            return Some(false);
        };
        // A crash can occur after spawn but before the PID or completed session is durable.
        let pid = attempt.pid?;
        if is_pid_alive(pid, attempt.pid_start_time.as_deref()) == Some(false)
            && attempt
                .session_id
                .as_deref()
                .is_some_and(|sid| !sid.is_empty())
            // Older managers saved session IDs before stop signals. Require an audited report too.
            && attempt.role == "worker" && attempt.report_path.is_some()
            && crate::disk_gate::snapshot_worktree(Path::new(&run.worktree_path)).is_ok_and(|disk|
                disk.git_ok && crate::supervisor::matching_report(attempt,&disk.rev_id))
        {
            return Some(true);
        }
        None
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Harness {
    Claude,
    Codex,
    Agy,
    Omp,
}

impl Harness {
    fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Agy => "agy",
            Self::Omp => "omp",
        }
    }
}

macro_rules! adapter {
    ($adapter:ident, $kind:ident, $timeout:expr) => {
        #[derive(Clone, Debug)]
        pub struct $adapter {
            pub binary: Option<String>,
            pub approval: String,
            pub check_auth: bool,
            pub timeout_seconds: f64,
        }

        impl Default for $adapter {
            fn default() -> Self {
                Self {
                    binary: None,
                    approval: if Harness::$kind == Harness::Omp {
                        "ask"
                    } else {
                        "auto"
                    }
                    .into(),
                    check_auth: false,
                    timeout_seconds: $timeout,
                }
            }
        }

        impl HarnessAdapter for $adapter {
            fn name(&self) -> &str {
                Harness::$kind.name()
            }

            fn preflight(
                &self,
                role: &str,
                worktree: &Path,
                _allowed_paths: &[String],
            ) -> PreflightResult {
                if Harness::$kind == Harness::Omp && self.approval != "auto" {
                    return PreflightResult {
                        harness: "omp".into(),
                        role: role.into(),
                        reason: "Unattended OMP requires explicit auto approval".into(),
                        ..Default::default()
                    };
                }
                preflight::probe(
                    Harness::$kind,
                    role,
                    worktree,
                    self.binary.as_deref(),
                    self.check_auth,
                    preflight::default_runner,
                )
            }

            fn execute_turn(
                &mut self,
                request: TurnRequest<'_>,
                on_process_started: Option<&mut ProcessStarted<'_>>,
            ) -> Result<TurnResult> {
                turn::execute(
                    Harness::$kind,
                    self.binary.as_deref(),
                    &self.approval,
                    self.check_auth,
                    self.timeout_seconds,
                    request,
                    on_process_started,
                    None,
                )
            }

            fn execute_supervised(
                &mut self,
                request: TurnRequest<'_>,
                store: &crate::store::StateStore,
                started: &mut ProcessStarted<'_>,
            ) -> Result<TurnResult> {
                turn::execute(
                    Harness::$kind,
                    self.binary.as_deref(),
                    &self.approval,
                    self.check_auth,
                    self.timeout_seconds,
                    request,
                    Some(started),
                    Some(store),
                )
            }
        }
    };
}

adapter!(ClaudeAdapter, Claude, 600.0);
adapter!(CodexAdapter, Codex, 600.0);
adapter!(AgyAdapter, Agy, 300.0);
adapter!(OmpAdapter, Omp, 600.0);

impl ClaudeAdapter {
    pub fn new(approval: &str, check_auth: bool) -> Self {
        Self {
            approval: approval.into(),
            check_auth,
            ..Self::default()
        }
    }
}

impl AgyAdapter {
    pub fn new(approval: &str, check_auth: bool) -> Self {
        Self {
            approval: approval.into(),
            check_auth,
            ..Self::default()
        }
    }
}

impl CodexAdapter {
    pub fn new(check_auth: bool) -> Self {
        Self {
            check_auth,
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests;
