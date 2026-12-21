//! Role-bound, non-interactive harnesses. A started turn is never silently retried.

pub mod agy;
mod child;
pub mod claude;
pub mod codex;
mod events;
pub use events::{Event, EventLog, Execution, Tool, WritePolicy};
mod omp;
mod omp_command;
pub use chaldea_settings::policy_parser;
pub(crate) use omp_command::validate_binding as validate_omp_binding;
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
pub use policy_parser::{parse_harness_policy, PolicyParseError, RoleBinding, RuntimePolicy};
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
    /// Delta-based adapters must attest that every completion was priced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_complete: Option<bool>,
    #[serde(default)]
    pub execution: Option<Execution>,
    pub cost_usd: f64,
    pub permission_request: Option<Value>,
    pub rate_limit_reset: Option<String>,
    pub summary: String,
    pub raw_output: String,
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

#[derive(Clone, Copy)]
pub struct Supervision<'a> {
    pub store: &'a crate::store::StateStore,
    pub(crate) permit: &'a crate::resources::Permit,
}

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
        guard: Supervision<'_>,
        started: &mut ProcessStarted<'_>,
    ) -> Result<TurnResult> {
        anyhow::ensure!(
            request.role != "worker" || guard.store.worker_timing(&request.run.run_id)?.is_none(),
            "Opaque adapter cannot enforce worker time limits"
        );
        guard.store.launch(
            request.attempt,
            request.run.owner_epoch,
            guard.permit,
            || Ok(((), None, None)),
        )?;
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
    fn writable(self, role: &str, approval: &str, paths: &[String]) -> bool {
        role == "worker" && !paths.is_empty() && (self == Self::Codex || approval == "auto")
    }

    fn write_policy(
        self,
        role: &str,
        approval: &str,
        root: &Path,
        paths: &[String],
    ) -> Result<WritePolicy> {
        anyhow::ensure!(
            matches!(role, "worker" | "reviewer"),
            "Invalid harness role"
        );
        if role == "reviewer" {
            return Ok(WritePolicy::ReadOnly);
        }
        let writable = self.writable(role, approval, paths);
        for path in paths {
            anyhow::ensure!(
                crate::disk_gate::valid_allowed_path(path),
                "Invalid write scope"
            );
            let path = path.replace('\\', "/");
            let path = path.trim_start_matches("./");
            let prefix = path.split(['*', '?', '[']).next().unwrap();
            let literal = if prefix.len() == path.len() {
                path.trim_end_matches('/')
            } else {
                prefix.rsplit_once('/').map_or("", |(dir, _)| dir)
            };
            if !literal.is_empty() {
                crate::disk_gate::parents_present(root, literal)?;
                anyhow::ensure!(
                    !crate::store::is_link(&root.join(literal))?,
                    "Redirected write scope"
                );
            }
            if writable && self == Self::Claude {
                claude::check_pattern(path)?;
            }
        }
        Ok(if !writable {
            WritePolicy::ReadOnly
        } else if self == Self::Claude {
            WritePolicy::PathRules
        } else {
            WritePolicy::PostAudit
        })
    }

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
                allowed_paths: &[String],
            ) -> PreflightResult {
                let policy = match Harness::$kind.write_policy(
                    role,
                    &self.approval,
                    worktree,
                    allowed_paths,
                ) {
                    Ok(policy) => policy,
                    Err(err) => {
                        return PreflightResult {
                            harness: self.name().into(),
                            role: role.into(),
                            reason: err.to_string(),
                            ..Default::default()
                        }
                    }
                };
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
                    policy != WritePolicy::ReadOnly,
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
                guard: Supervision<'_>,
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
                    Some(guard),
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
