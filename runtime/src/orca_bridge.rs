//! Read-only Orca observation (D031). Detaching never changes run or task status.
use crate::adapters::{resolve_binary, run_capture, Captured};
use crate::decisions::build_decision_summary;
use crate::models::{OutboxStatus, RunStatus, TaskStatus};
use crate::scheduler::{Scheduler, Selection};
use crate::store::StateStore;
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::{env, path::Path, time::Duration};

const MACOS_ORCA_BIN: &str = "/Applications/Orca.app/Contents/Resources/bin/orca";

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct OrcaReadiness {
    pub available: bool,
    pub ready: bool,
    pub binary: Option<String>,
    pub app_running: bool,
    pub runtime_reachable: bool,
    pub runtime_state: Option<String>,
    pub caller_session_id: Option<String>,
    pub reason: String,
}

fn resolve_with(
    command: &str,
    dev_root: &str,
    platform: &str,
    which: impl Fn(&str) -> Option<String>,
    is_file: impl Fn(&str) -> bool,
) -> Option<String> {
    let command = command.trim();
    if !command.is_empty() {
        return if is_file(command) {
            Some(command.into())
        } else {
            which(command)
        };
    }
    if !dev_root.trim().is_empty() {
        return which("orca-dev");
    }
    // Bare orca on Linux normally starts the GNOME screen reader.
    if platform.starts_with("linux") {
        return which("orca-ide");
    }
    which("orca")
        .or_else(|| (platform == "macos" && is_file(MACOS_ORCA_BIN)).then(|| MACOS_ORCA_BIN.into()))
}

pub fn resolve_orca_binary() -> Option<String> {
    resolve_with(
        &env::var("ORCA_CLI_COMMAND").unwrap_or_default(),
        &env::var("ORCA_DEV_REPO_ROOT").unwrap_or_default(),
        env::consts::OS,
        |name| resolve_binary(name, None),
        |path| Path::new(path).is_file(),
    )
}

pub fn probe_orca_readiness(binary: Option<&str>) -> OrcaReadiness {
    probe_with(
        binary.map(str::to_owned).or_else(resolve_orca_binary),
        run_capture,
    )
}

fn probe_with(
    binary: Option<String>,
    runner: impl FnOnce(&str, &[&str], &Path, Duration) -> Result<Captured>,
) -> OrcaReadiness {
    let Some(binary) = binary.filter(|s| !s.is_empty()) else {
        return OrcaReadiness {
            reason: "orca CLI not installed or not resolved on host".into(),
            ..Default::default()
        };
    };
    let output = runner(
        &binary,
        &["status", "--json"],
        Path::new("."),
        Duration::from_secs(10),
    );
    let mut rd = OrcaReadiness {
        available: true,
        binary: Some(binary),
        ..Default::default()
    };
    let output = match output {
        Ok(output) => output,
        Err(error) => {
            rd.reason = format!("orca status failed: {error}");
            return rd;
        }
    };
    if output.code != 0 {
        let text = if output.stderr.is_empty() {
            output.stdout
        } else {
            output.stderr
        };
        let detail: String = text.trim().chars().take(200).collect();
        rd.reason = format!("orca status exited {}: {detail}", output.code);
        return rd;
    }
    let data: Value = match serde_json::from_str(&output.stdout) {
        Ok(data) => data,
        Err(error) => {
            rd.reason = format!("orca status returned invalid JSON: {error}");
            return rd;
        }
    };
    let payload = data
        .get("result")
        .filter(|p| p.is_object())
        .unwrap_or(&data);
    rd.app_running = payload["app"]["running"] == true;
    rd.runtime_reachable = payload["runtime"]["reachable"] == true;
    rd.runtime_state = payload["runtime"]["state"].as_str().map(str::to_owned);
    rd.caller_session_id = payload["caller"]["orcaSessionId"]
        .as_str()
        .map(str::to_owned);
    rd.ready =
        rd.app_running && (rd.runtime_reachable || rd.runtime_state.as_deref() == Some("ready"));
    rd.reason = if rd.ready {
        "ready".into()
    } else {
        let flag = |value| if value { "True" } else { "False" };
        format!(
            "app.running={}, runtime.reachable={}, state={}",
            flag(rd.app_running),
            flag(rd.runtime_reachable),
            rd.runtime_state.as_deref().unwrap_or("None")
        )
    };
    rd
}

pub fn observe_run_snapshot(
    store: &StateStore,
    run_id: &str,
    probe_orca: bool,
    orca_readiness: Option<&OrcaReadiness>,
) -> Result<Value> {
    let probe = (orca_readiness.is_none() && probe_orca).then(|| probe_orca_readiness(None));
    // A manager can dispatch and exit while status reads different tables.
    let observer = store.connect()?;
    let version = || observer.query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0));
    let before = version()?;
    let run = store.get_run(run_id)?;
    let tasks = store.list_tasks(run_id)?;
    let attempts = store.list_attempts(run_id)?;
    let actions = store.list_outbox(run_id)?;
    let worker = run
        .active_writer_attempt_id
        .and_then(|id| attempts.iter().find(|a| a.attempt_id == id));
    let (last_progress_at, metrics) = store.execution_metrics(&run, &tasks, &attempts, &actions)?;
    let mut summary = build_decision_summary(store, run_id)?;
    let decisions = summary["open_decisions"]
        .as_array()
        .context("Missing open decisions")?;
    // The verification marker can outlive a crashed manager without a SQLite commit.
    let present = store.manager_present(run_id)?;
    let activity = crate::resources::recovery::Activity::inspect(store, &run, &attempts, &actions)?;
    let waits = store.waits(run_id)?;
    let mut unknown = Vec::new();
    let mut held = Vec::new();
    let mut prepaid_wait = false;
    for action in actions {
        match action.status {
            OutboxStatus::DispatchedUnknown => unknown.push(action.action_id),
            OutboxStatus::ReconcileHold => held.push(action),
            OutboxStatus::Prepared if run.status == RunStatus::BudgetExhausted => {
                prepaid_wait |= waits
                    .iter()
                    .any(|w| w["kind"] == "resource" && w["task_id"] == action.task_id)
                    && tasks.iter().any(|t| {
                        t.task_id == action.task_id
                            && crate::store::ready_for_kind(t.status, action.kind)
                    });
            }
            _ => {}
        }
    }
    let verification_hold = activity.verification;
    let mut limits = store.limit_status(run_id)?;
    let selection = if !present
        || !waits.is_empty()
        || !decisions.is_empty()
        || limits["budget_max_retries"].is_number()
        || verification_hold
    {
        Some(Scheduler::new(store).select(&run)?)
    } else {
        None
    };
    if let Some(Selection::Limited(reason)) = selection {
        if limits["stop_reason"].is_null() {
            limits["stop_reason"] = reason.into();
        }
    }
    let runnable = matches!(selection, Some(Selection::Runnable(..)));
    let eligible = runnable
        || (!tasks.is_empty() && tasks.iter().all(|t| t.status == TaskStatus::Done))
        || store.pending_pass(&tasks)?.is_some();
    let decision_blocked = !decisions.is_empty() && !runnable;
    let waiting_reason = match run.status {
        RunStatus::Completed => "completed".into(),
        RunStatus::Cancelled => "cancelled".into(),
        RunStatus::BudgetExhausted
            if crate::store::launch_allowed(&run)
                && limits["stop_reason"].is_null()
                && (runnable || prepaid_wait) =>
        {
            if verification_hold {
                "verification_hold"
            } else {
                "ready"
            }
            .into()
        }
        RunStatus::BudgetExhausted => "budget_exhausted".into(),
        RunStatus::Escalated => "escalated".into(),
        RunStatus::Active if !unknown.is_empty() => {
            format!("reconciling_unknown_actions:{unknown:?}")
        }
        RunStatus::Active if !held.is_empty() => {
            let ids: Vec<_> = held.iter().map(|a| a.action_id).collect();
            format!("reconcile_hold:{ids:?}")
        }
        RunStatus::Active if verification_hold => "verification_hold".into(),
        RunStatus::Active => {
            if let Some(a) = worker {
                format!("worker_running:task={},attempt={}", a.task_id, a.attempt_id)
            } else if !decisions.is_empty() {
                let ids: Vec<_> = decisions
                    .iter()
                    .map(|d| d["decision_id"].as_i64())
                    .collect::<Option<_>>()
                    .context("Missing decision ID")?;
                if decision_blocked {
                    format!("waiting_human_decisions:{ids:?}")
                } else {
                    format!("partial_decisions_open:{ids:?}_independent_tasks_ready")
                }
            } else {
                "ready".into()
            }
        }
    };
    let orca = orca_readiness.or(probe.as_ref()).map(|rd| {
        json!({
            "available": rd.available, "ready": rd.ready, "binary": rd.binary,
            "reason": rd.reason, "attached": run.orca_attached,
        })
    });
    let mut snapshot = json!({
        "run_id": run.run_id, "status": run.status, "owner_epoch": run.owner_epoch,
        "owner_id": run.owner_id, "worktree_path": run.worktree_path, "base_rev": run.base_rev,
        "last_progress_at": last_progress_at, "lease_heartbeat_at": run.lease_heartbeat_at,
        "updated_at": run.updated_at,
        "turns_used": run.turns_used, "budget_max_turns": run.budget_max_turns,
        "cost_usd": run.cost_usd, "budget_max_usd": run.budget_max_usd,
        "completions": run.completions, "waiting_reason": waiting_reason,
        "verification_hold": verification_hold,
    });
    snapshot["limits"] = limits;
    snapshot["manager_present"] = present.into();
    snapshot["progress_stalled"] = (present
        && run.status == RunStatus::Active
        && chrono::DateTime::parse_from_rfc3339(&last_progress_at)
            .is_ok_and(|at| chrono::Utc::now().signed_duration_since(at).num_seconds() >= 300))
    .into();
    if run.status == RunStatus::Active && !snapshot["limits"]["stop_reason"].is_null() {
        snapshot["waiting_reason"] = snapshot["limits"]["stop_reason"].clone();
    }
    if !waits.is_empty()
        && snapshot["waiting_reason"] == "ready"
        && matches!(selection, Some(Selection::Idle))
    {
        snapshot["waiting_reason"] = "waiting_event".into();
        snapshot["progress_stalled"] = false.into();
    }
    snapshot["waits"] = waits.into();
    snapshot["session_hold"] = (!present && store.has_open_sessions(run_id)?).into();
    snapshot["review_findings"] = store.findings(run_id, None)?.into();
    snapshot["retry_plans"] = serde_json::to_value(
        tasks
            .iter()
            .filter(|t| t.consecutive_failures > 0)
            .map(|t| store.retry_plan(t))
            .collect::<Result<Vec<_>>>()?,
    )?;
    snapshot["verification"] = store.check_receipts(&run, &tasks)?.into();
    snapshot["metrics"] = metrics;
    snapshot["active_worker"] = worker.map_or(Value::Null, |a| {
        json!({
            "attempt_id": a.attempt_id, "task_id": a.task_id, "role": a.role, "harness": a.harness,
            "model": a.model, "pid": a.pid, "session_id": a.session_id, "started_at": a.started_at,
        })
    });
    let trees = store.pass_trees(run_id)?;
    snapshot["tasks"] = tasks.into_iter().map(|t| json!({
        "task_id": t.task_id, "title": t.title, "status": t.status, "review_round": t.review_round,
        "consecutive_failures": t.consecutive_failures,
        "reported_rev": t.reported_rev, "verified_rev": t.verified_rev, "pass_rev": t.pass_rev,
        "pass_tree": trees.get(&t.task_id),
    })).collect();
    snapshot["open_decisions"] = summary["open_decisions"].take();
    snapshot["held_actions"] = held
        .into_iter()
        .map(|a| {
            json!({
                "action_id": a.action_id, "task_id": a.task_id, "status": a.status,
            })
        })
        .collect();
    snapshot["orca"] = orca.unwrap_or(Value::Null);
    snapshot["observation_changed"] = (version()? != before).into();
    snapshot["recovery"] = activity.advice(&run, &snapshot, eligible, decision_blocked);
    Ok(snapshot)
}

pub fn attach_orca(store: &StateStore, run_id: &str) -> Result<Value> {
    store.set_orca_attached(run_id, true)?;
    observe_run_snapshot(store, run_id, true, None)
}

pub fn detach_orca(store: &StateStore, run_id: &str) -> Result<Value> {
    store.set_orca_attached(run_id, false)?;
    observe_run_snapshot(store, run_id, false, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn d031_orca_binary_resolution_and_no_silent_dev_fallthrough() {
        let which = |name: &str| match name {
            "orca" => Some("/usr/bin/orca".into()),
            "orca-ide" => Some("/usr/local/bin/orca-ide".into()),
            "orca-dev" => Some("/dev/orca-dev".into()),
            _ => None,
        };
        let production_only = |name: &str| (name == "orca").then(|| "/usr/bin/orca".into());
        assert_eq!(
            resolve_with("", "", "linux", which, |_| false).as_deref(),
            Some("/usr/local/bin/orca-ide")
        );
        assert_eq!(
            resolve_with("", "", "linux", production_only, |_| false),
            None
        );
        assert_eq!(
            resolve_with("", "/src/orca", "macos", which, |_| false).as_deref(),
            Some("/dev/orca-dev")
        );
        assert_eq!(
            resolve_with("", "/src/orca", "macos", production_only, |_| true),
            None
        );
        assert_eq!(
            resolve_with(" /custom/orca ", "", "macos", which, |p| p
                == "/custom/orca")
            .as_deref(),
            Some("/custom/orca")
        );
        assert_eq!(
            resolve_with("/missing", "/src/orca", "macos", which, |_| false),
            None
        );
        assert_eq!(
            resolve_with("", "", "macos", |_| None, |p| p == MACOS_ORCA_BIN).as_deref(),
            Some(MACOS_ORCA_BIN)
        );
    }

    #[test]
    fn probe_reads_only_status_and_handles_unavailable_hosts() {
        assert!(!probe_orca_readiness(Some("")).ready);
        let status = |code, stdout: &str| {
            probe_with(Some("/bin/orca".into()), |bin, args, _, timeout| {
                assert_eq!(bin, "/bin/orca");
                assert_eq!(args, ["status", "--json"]);
                assert_eq!(timeout, Duration::from_secs(10));
                Ok(Captured {
                    code,
                    stdout: stdout.into(),
                    stderr: String::new(),
                })
            })
        };
        let ready = status(
            0,
            r#"{"result":{"app":{"running":true},"runtime":{"reachable":true,"state":"ready"}}}"#,
        );
        assert!(ready.ready);
        let direct = status(
            0,
            r#"{"app":{"running":true},"runtime":{"state":"ready"},"caller":{"orcaSessionId":"observer"}}"#,
        );
        assert!(direct.ready);
        assert_eq!(direct.caller_session_id.as_deref(), Some("observer"));
        assert_eq!(
            status(0, r#"{"runtime":{"reachable":true}}"#).reason,
            "app.running=False, runtime.reachable=True, state=None"
        );
        assert!(status(0, "not JSON")
            .reason
            .starts_with("orca status returned invalid JSON:"));
        assert_eq!(status(3, "offline").reason, "orca status exited 3: offline");
        let timeout = probe_with(Some("/bin/orca".into()), |_, _, _, _| {
            anyhow::bail!("timeout")
        });
        assert!(timeout.available && !timeout.ready);
        assert_eq!(timeout.reason, "orca status failed: timeout");
    }
}
