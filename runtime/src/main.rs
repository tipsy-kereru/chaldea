//! Command-line interface for the single-host Chaldea run manager.
mod workflow;
use anyhow::{ensure, Context, Result};
use chaldea_runtime::adapters::{
    parse_harness_policy, probe_agy_capabilities, probe_claude_capabilities,
    probe_codex_capabilities, probe_omp_capabilities, resolve_binary, AgyAdapter, ClaudeAdapter,
    CodexAdapter, HarnessAdapter, OmpAdapter, PolicyParseError, RuntimePolicy,
};
use chaldea_runtime::decisions::{build_decision_summary, format_decision_table};
use chaldea_runtime::disk_gate::{git_command, snapshot_worktree};
use chaldea_runtime::models::{RunRecord, TaskSpec};
use chaldea_runtime::orca_bridge::{attach_orca, detach_orca, observe_run_snapshot};
use chaldea_runtime::session_ledger::{
    check_sessions, list_sessions, mark_reconciled, register_session, sweep_sessions,
    DefaultSessionCloser, RegisterSession, SessionRole, SessionSurface,
};
use chaldea_runtime::store::{
    default_state_dir, resolve_git_common_root, validate_state_dir, RunLimits, StateStore,
    DEFAULT_DB_FILENAME,
};
use chaldea_runtime::supervisor::{validate_run_id, SupervisorTickReport, UnattendedSupervisor};
use chaldea_runtime::trace_export::write_runtime_trace;
use clap::{Parser, Subcommand};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{self, ExitCode},
    time::Duration,
};
use uuid::Uuid;

#[derive(Parser)]
#[command(
    name = "chaldea-runtime",
    version,
    about = "Single-host workflow and unattended run manager for Chaldea"
)]
struct Cli {
    /// External state directory (must reside outside the repository/worktree)
    #[arg(long)]
    state_dir: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(clap::Args)]
struct ManagerOptions {
    /// Run in the foreground until stopped, waiting for decisions within the deadline
    #[arg(long, requires = "agents_md")]
    watch: bool,
    #[arg(long, value_parser = ["light", "standard", "hard"],
        default_value = "standard", requires = "agents_md")]
    worker_tier: String,
    #[arg(long, default_value_t = 5.0, requires = "agents_md")]
    stability_seconds: f64,
    #[arg(long, requires = "agents_md")]
    check_auth: bool,
}

fn duration_seconds(value: &str) -> Result<i64, &'static str> {
    const ERROR: &str = "expected a positive whole duration in s, m, h or d (maximum 365d)";
    let mut digits = value.chars();
    let unit = match digits.next_back() {
        Some('s') => 1,
        Some('m') => 60,
        Some('h') => 3600,
        Some('d') => 86400,
        _ => return Err(ERROR),
    };
    let digits = digits.as_str();
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ERROR);
    }
    digits
        .parse::<i64>()
        .ok()
        .and_then(|n| n.checked_mul(unit))
        .filter(|s| (1..=365 * 86400).contains(s))
        .ok_or(ERROR)
}

#[derive(Subcommand)]
enum Command {
    /// Discover the installed private workflow binding, or run its approved plan by key
    Handoff(workflow::Handoff),
    /// Record a cancelled worker's exit without starting a manager or settling the held send
    ArchiveCancelled(workflow::Archive),
    /// Hand off a top-level execution plan to a detached supervisor, or rejoin it
    Workflow(workflow::Options),
    /// Persist an approved run and optionally watch it
    Start {
        #[arg(long)]
        worktree: PathBuf,
        #[arg(long)]
        repo_root: Option<PathBuf>,
        /// Opt into trusted project preferences and this private global directory
        #[arg(long, requires = "settings_host")]
        settings_global: Option<PathBuf>,
        /// Separate machine-local directory for host limits
        #[arg(long, requires = "settings_global")]
        settings_host: Option<PathBuf>,
        /// JSON file defining approved tasks
        #[arg(long)]
        spec: PathBuf,
        #[arg(long)]
        run_id: Option<String>,
        #[arg(long, default_value_t = 6)]
        budget_turns: i64,
        #[arg(long, default_value_t = 5.0)]
        budget_usd: f64,
        /// Wall time from creation (s/m/h/d); defaults to 24h with --watch
        #[arg(long, value_parser = duration_seconds, default_value_if("watch", "true", "24h"))]
        deadline: Option<i64>,
        /// Active attempt time (s/m/h/d), excluding idle waits
        #[arg(long, value_parser = duration_seconds)]
        budget_active: Option<i64>,
        /// Worker turn limit (s/m/h/d), or progress interval with --worker-max-time
        #[arg(long, value_parser = duration_seconds)]
        worker_timeout: Option<i64>,
        /// Absolute cap for the same worker; only in-scope changes extend it
        #[arg(long, value_parser = duration_seconds, requires = "worker_timeout")]
        worker_max_time: Option<i64>,
        #[arg(long, value_parser = clap::value_parser!(i64).range(1..))]
        budget_tokens: Option<i64>,
        #[arg(long, value_parser = clap::value_parser!(i64).range(0..))]
        budget_retries: Option<i64>,
        #[arg(long)]
        owner_id: Option<String>,
        /// Baseline AGENTS.md with chaldea-harness policy for --watch
        #[arg(long, requires = "watch")]
        agents_md: Option<PathBuf>,
        #[command(flatten)]
        manager: ManagerOptions,
    },
    /// Verify a project with an approved external profile, without starting a workflow
    Verify {
        #[arg(long)]
        worktree: PathBuf,
        #[arg(long)]
        profile: Option<PathBuf>,
        #[arg(long)]
        json: bool,
        /// Assemble a Verification-First Review Dossier alongside check results (D042)
        #[arg(long)]
        dossier: bool,
        /// Optional run ID for session hygiene checks inside --dossier
        #[arg(long, requires = "dossier")]
        run_id: Option<String>,
    },
    /// Manage run-owned session ledger, single-target sweep, and completion gate (D042)
    Session {
        #[command(subcommand)]
        action: SessionCommand,
    },
    /// Read-only trunk-based development checks; grants no merge or deletion authority
    Trunk {
        #[command(subcommand)]
        action: chaldea_runtime::trunk::Trunk,
    },
    /// Check installed harness unattended permission capabilities
    Preflight {
        #[arg(long)]
        worktree: PathBuf,
        #[arg(long, value_parser = ["claude", "codex", "agy", "omp", "all"], default_value = "all")]
        harness: String,
        #[arg(long, value_parser = ["worker", "reviewer"], default_value = "worker")]
        role: String,
        #[arg(long)]
        check_auth: bool,
        #[arg(long, requires = "settings_host")]
        settings_global: Option<PathBuf>,
        #[arg(long, requires = "settings_global")]
        settings_host: Option<PathBuf>,
    },
    /// List this run's host reservations or release one after confirming all associated exits
    Slots {
        #[arg(long)]
        run_id: String,
        #[arg(long, requires = "confirm_exit")]
        release: Option<String>,
        #[arg(long, requires = "release")]
        confirm_exit: bool,
    },
    /// Project-scoped historical outcomes and advisory strategy comparisons (JSON)
    Insights {
        #[arg(long)]
        run_id: String,
    },
    /// Show run progress, active worker, waiting reason, and decisions
    Status {
        #[arg(long)]
        run_id: String,
        #[arg(long)]
        no_orca_probe: bool,
        #[arg(long)]
        json: bool,
    },
    /// Gate a fresh task on a trusted event before watching a run with a deadline
    WaitFor {
        #[arg(long)]
        run_id: String,
        #[arg(long)]
        task_id: i64,
        #[arg(long, value_parser = ["build", "test", "ci"])]
        kind: String,
        #[arg(long)]
        event_id: String,
    },
    /// Release a task's matching event gate, even while the manager is watching
    Signal {
        #[arg(long)]
        run_id: String,
        #[arg(long)]
        task_id: i64,
        #[arg(long)]
        event_id: String,
    },
    /// Show consolidated pending human decisions
    Decisions {
        #[arg(long)]
        run_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Approve or reject a pending decision gate
    Decide {
        #[arg(long)]
        run_id: String,
        #[arg(long)]
        task_id: i64,
        /// Exact ID displayed by decisions; an approval never transfers to a later decision
        #[arg(long)]
        decision_id: i64,
        #[arg(long, conflicts_with = "reject", required_unless_present = "reject")]
        approve: bool,
        #[arg(long)]
        reject: bool,
        #[arg(long, default_value = "")]
        note: String,
    },
    /// Cancel a run (prevents any new turns)
    Cancel {
        #[arg(long)]
        run_id: String,
    },
    /// Re-acquire lease, reconcile unknown actions, and advance run
    Resume {
        #[arg(long)]
        run_id: String,
        /// Baseline AGENTS.md with chaldea-harness policy
        #[arg(long)]
        agents_md: PathBuf,
        #[arg(long)]
        owner_id: Option<String>,
        #[arg(long, default_value_t = 20, conflicts_with = "watch")]
        max_steps: usize,
        #[command(flatten)]
        manager: ManagerOptions,
    },
    /// Export run trace JSON for Lean chaldea-trace --runtime-single
    ExportTrace {
        #[arg(long)]
        run_id: String,
        #[arg(long)]
        output: PathBuf,
    },
    /// Attach read-only Orca observation to a run
    OrcaAttach {
        #[arg(long)]
        run_id: String,
    },
    /// Detach Orca observation without cancelling the run
    OrcaDetach {
        #[arg(long)]
        run_id: String,
    },
}

#[derive(Subcommand)]
enum SessionCommand {
    /// Register a run-owned worker, reviewer, research, verify, or helper session
    Register {
        #[arg(long)]
        run_id: String,
        #[arg(long)]
        task_id: i64,
        #[arg(long, value_parser = ["worker", "reviewer", "research", "verify", "helper"])]
        role: String,
        #[arg(long, value_parser = ["orca-worker", "orca-terminal", "claude", "omp", "pid"])]
        surface: String,
        #[arg(long)]
        handle: String,
        #[arg(long)]
        pid: Option<u32>,
        #[arg(long)]
        keep_reason: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Mark a run-owned task session as reconciled and ready for immediate sweep
    Reconcile {
        #[arg(long)]
        run_id: String,
        #[arg(long)]
        task_id: i64,
        #[arg(long)]
        handle: String,
        #[arg(long)]
        json: bool,
    },
    /// Close reconciled sessions owned by this run; --include-kept includes reconciled holds
    Sweep {
        #[arg(long)]
        run_id: String,
        #[arg(long)]
        task_id: Option<i64>,
        #[arg(long)]
        include_kept: bool,
        #[arg(long)]
        json: bool,
    },
    /// Fail closed if any completed (or, with --final, any) run-owned session stays open
    Check {
        #[arg(long)]
        run_id: String,
        #[arg(long = "final")]
        final_gate: bool,
        #[arg(long)]
        json: bool,
    },
    /// List recorded sessions read-only
    List {
        #[arg(long)]
        run_id: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

fn load_task_specs(path: &Path) -> Result<Vec<TaskSpec>> {
    let mut data: Value = serde_json::from_slice(&fs::read(path)?)?;
    if data.is_object() {
        data = data["tasks"].take();
    }
    let message = "Task spec JSON must contain a non-empty 'tasks' list";
    let items = data
        .as_array_mut()
        .filter(|v| !v.is_empty())
        .context(message)?;
    let mut specs = Vec::with_capacity(items.len());
    for (index, item) in items.iter_mut().enumerate() {
        let fields = item.as_object_mut().context("Expected a task object")?;
        fields
            .entry("task_id")
            .or_insert_with(|| Value::from(index + 1));
        for key in ["allowed_paths", "dod_commands"] {
            fields
                .entry(key)
                .or_insert_with(|| Value::Array(Vec::new()));
        }
        // Accept decimal IDs and non-string command arguments in existing task files.
        let as_id = |id: &mut Value| -> Result<()> {
            if let Some(s) = id.as_str() {
                *id = Value::from(s.trim().parse::<i64>()?);
            }
            Ok(())
        };
        as_id(&mut item["task_id"])?;
        if let Some(ids) = item.get_mut("depends_on").and_then(Value::as_array_mut) {
            ids.iter_mut().try_for_each(as_id)?;
        }
        let as_text = |v: &mut Value| {
            if !v.is_string() {
                *v = Value::String(match v {
                    Value::Null => "None".into(),
                    Value::Bool(true) => "True".into(),
                    Value::Bool(false) => "False".into(),
                    _ => v.to_string(),
                });
            }
        };
        for key in ["title", "spec"] {
            as_text(
                item.get_mut(key)
                    .with_context(|| format!("Missing task field: {key}"))?,
            );
        }
        if let Some(paths) = item["allowed_paths"].as_array_mut() {
            paths.iter_mut().for_each(as_text);
        }
        if let Some(commands) = item["dod_commands"].as_array_mut() {
            for command in commands {
                if let Some(args) = command.as_array_mut() {
                    args.iter_mut().for_each(as_text);
                }
            }
        }
        let mut task: TaskSpec = serde_json::from_value(item.take())?;
        let contract = chaldea_runtime::verification::Contract::compile(
            task.verification.take(),
            &task.dod_commands,
        )?;
        if task.dod_commands.is_empty() {
            task.dod_commands = contract.checks.iter().map(|c| c.argv.clone()).collect();
        }
        task.verification = (!contract.checks.is_empty()).then_some(contract);
        specs.push(task);
    }
    Ok(specs)
}

fn load_baseline_policy(
    agents_md: &Path,
    worktree: &Path,
    base_rev: &str,
    worker_tier: &str,
) -> Result<RuntimePolicy> {
    // Reject aliases before resolution can turn a worktree redirect into an external policy.
    ensure!(
        !agents_md
            .components()
            .any(|c| c == std::path::Component::ParentDir),
        PolicyParseError("Refusing parent traversal in policy path".into())
    );
    let root = validate_state_dir(worktree, &[])?;
    let path = std::path::absolute(agents_md)?;
    let policy = validate_state_dir(&path, &[])
        .with_context(|| PolicyParseError("Refusing redirected worktree policy file".into()))?;
    ensure!(
        policy.is_file(),
        PolicyParseError("Expected a policy file".into())
    );
    if let Ok(local) = path.strip_prefix(std::path::absolute(worktree)?) {
        ensure!(
            root.join(local) == policy,
            PolicyParseError("Refusing redirected worktree policy file".into())
        );
    }
    let Ok(relative) = policy.strip_prefix(&root) else {
        return parse_harness_policy(&policy, worker_tier);
    };
    let rel = relative.to_str().context("Invalid policy path")?;
    #[cfg(windows)]
    let rel = &rel.replace('\\', "/");
    let git = |args: &[&str]| git_command().current_dir(&root).args(args).output();
    let status = git(&["--literal-pathspecs", "status", "--porcelain", "--", rel])?;
    ensure!(
        status.status.success(),
        PolicyParseError(format!(
            "Failed to verify baseline status of {rel}: {}",
            String::from_utf8_lossy(&status.stderr)
        ))
    );
    ensure!(status.stdout.is_empty(), PolicyParseError(format!(
        "Refusing to read dirty worktree policy file {rel}; commit/restore baseline AGENTS.md first")));
    let head = base_rev.split_once(':').map_or(base_rev, |(head, _)| head);
    ensure!(
        !head.is_empty(),
        PolicyParseError("Missing baseline revision".into())
    );
    let object = format!("{head}:{rel}");
    let show = git(&["show", "--end-of-options", &object])?;
    ensure!(
        show.status.success(),
        PolicyParseError(format!(
            "Could not read baseline {object}: {}",
            String::from_utf8_lossy(&show.stderr)
        ))
    );
    let mut baseline = tempfile::NamedTempFile::new()?;
    baseline.write_all(&show.stdout)?;
    parse_harness_policy(baseline.path(), worker_tier)
}

fn owner_id(owner: Option<String>) -> String {
    owner
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("pid-{}", process::id()))
}

impl ManagerOptions {
    fn supervisor<'a>(
        &self,
        store: &'a StateStore,
        agents_md: &Path,
        worktree: &Path,
        base_rev: &str,
    ) -> Result<UnattendedSupervisor<'a>> {
        let policy = load_baseline_policy(agents_md, worktree, base_rev, &self.worker_tier)?;
        self.with_policy(store, policy)
    }

    fn with_policy<'a>(
        &self,
        store: &'a StateStore,
        policy: RuntimePolicy,
    ) -> Result<UnattendedSupervisor<'a>> {
        let interval = Duration::try_from_secs_f64(self.stability_seconds)?;
        let mut adapters: HashMap<String, Box<dyn HarnessAdapter>> = HashMap::new();
        adapters.insert(
            "claude".into(),
            Box::new(ClaudeAdapter::new(&policy.approval, self.check_auth)),
        );
        adapters.insert("codex".into(), Box::new(CodexAdapter::new(self.check_auth)));
        adapters.insert(
            "agy".into(),
            Box::new(AgyAdapter::new(&policy.approval, self.check_auth)),
        );
        adapters.insert(
            "omp".into(),
            Box::new(OmpAdapter {
                approval: policy.approval.clone(),
                check_auth: self.check_auth,
                ..Default::default()
            }),
        );
        Ok(UnattendedSupervisor::new(store, adapters, policy, interval))
    }
}

fn run_manager(
    store: &StateStore,
    mut supervisor: UnattendedSupervisor<'_>,
    run_id: &str,
    owner: &str,
    max_steps: Option<usize>,
) -> Result<Value> {
    let rec = if max_steps.is_none() {
        supervisor.resume_watch(run_id, owner)?
    } else {
        supervisor.resume_and_reconcile(run_id, owner)?
    };
    let step = |s: SupervisorTickReport| json!({"status": s.run_status, "progressed": s.progressed, "notes": s.notes});
    let steps = match max_steps {
        Some(n) => supervisor
            .run_until_idle(run_id, rec.epoch, n)?
            .into_iter()
            .map(step)
            .collect(),
        None => {
            eprintln!("Watching run {run_id}");
            Value::Array(vec![step(supervisor.watch(run_id, rec.epoch)?)])
        }
    };
    let mut result = json!({"run_id": run_id, "epoch": rec.epoch, "reconcile_notes": rec.notes});
    result["steps"] = steps;
    result["final_snapshot"] = observe_run_snapshot(store, run_id, false, None)?;
    Ok(result)
}

fn print_status(store: &StateStore, run_id: &str, snap: &Value) -> Result<()> {
    println!(
        "Run {run_id}: status={} epoch={} turns={}/{} waiting={}",
        snap["status"].as_str().unwrap(),
        snap["owner_epoch"],
        snap["turns_used"],
        snap["budget_max_turns"],
        snap["waiting_reason"].as_str().unwrap()
    );
    println!(
        "  recovery: {} — {}",
        snap["recovery"]["route"].as_str().unwrap(),
        snap["recovery"]["reason"].as_str().unwrap()
    );
    if snap["verification_hold"] == true && snap["waiting_reason"] != "verification_hold" {
        println!("  worktree: verification_hold");
    }
    for task in snap["tasks"].as_array().unwrap() {
        println!(
            "  task {} ({}): {} round={}",
            task["task_id"],
            task["title"].as_str().unwrap(),
            task["status"].as_str().unwrap(),
            task["review_round"]
        );
    }
    for wait in snap["waits"].as_array().unwrap() {
        println!(
            "  task {}: wait={} event={} wake_at={}",
            wait["task_id"],
            wait["kind"].as_str().unwrap(),
            wait["event_id"].as_str().unwrap_or("-"),
            wait["wake_at"].as_str().unwrap_or("-")
        );
    }
    if !snap["open_decisions"].as_array().unwrap().is_empty() {
        println!(
            "{}",
            format_decision_table(&build_decision_summary(store, run_id)?)
        );
    }
    Ok(())
}

fn main() -> Result<ExitCode> {
    let cli = Cli::parse();
    ensure!(
        cli.state_dir.is_none()
            || !matches!(
                cli.command,
                Command::Handoff(_) | Command::ArchiveCancelled(_)
            ),
        "Handoff uses the bound host state; --state-dir is not allowed"
    );
    if matches!(
        &cli.command,
        Command::Session { .. }
            | Command::Verify {
                run_id: Some(_),
                ..
            }
    ) {
        ensure!(
            cli.state_dir.as_ref().is_some_and(|p| p.is_absolute()),
            "Supply the trusted absolute --state-dir from the host receipt before the command"
        );
    }
    let state_dir = std::cell::LazyCell::new(|| cli.state_dir.unwrap_or_else(default_state_dir));
    if matches!(
        &cli.command,
        Command::Start { .. }
            | Command::Resume { .. }
            | Command::Workflow(_)
            | Command::Handoff(_)
            | Command::ArchiveCancelled(_)
    ) {
        ensure!(
            std::env::var_os("CHALDEA_MANAGED_TURN").is_none(),
            "A managed turn cannot start or resume another manager"
        );
    }
    // Existing-run commands recheck isolation before acting.
    let existing = |id: &str| -> Result<(StateStore, RunRecord)> {
        let store = StateStore::open(&state_dir, &[], DEFAULT_DB_FILENAME, false)?;
        let run = store.validate_run_isolation(id, &[])?;
        Ok((store, run))
    };
    // Keep the manager lock through reconciliation, dispatch and final output.
    let _manager_lock;
    let output = match cli.command {
        Command::Handoff(options) => return workflow::handoff(options),
        Command::ArchiveCancelled(options) => return workflow::archive(options),
        Command::Workflow(options) => return workflow::launch(options, &state_dir),
        Command::Trunk { action } => return Ok(ExitCode::from(action.run())),
        Command::Verify {
            worktree,
            profile,
            json,
            dossier,
            run_id,
        } => {
            let report = chaldea_runtime::profile::verify_with_options(
                &worktree,
                profile.as_deref(),
                dossier,
                run_id.as_deref(),
                run_id.as_ref().map(|_| state_dir.as_path()),
            )
            .unwrap_or_else(
                |_| json!({"verdict":"BLOCKED","reason":"invalid_profile_or_environment"}),
            );
            let verdict = report["verdict"].as_str().unwrap_or("BLOCKED");
            if json {
                println!("{report}");
            } else {
                println!("{verdict}");
            }
            return Ok(match verdict {
                "PASS" => ExitCode::SUCCESS,
                "FAIL" => ExitCode::FAILURE,
                _ => ExitCode::from(2),
            });
        }
        Command::Session { action } => {
            let read_only = matches!(
                action,
                SessionCommand::Check { .. } | SessionCommand::List { .. }
            );
            ensure!(
                read_only || std::env::var_os("CHALDEA_MANAGED_TURN").is_none(),
                "Managed turns cannot change session ownership or close sessions"
            );
            let cwd = std::env::current_dir()?;
            let state = validate_state_dir(&state_dir, &[&cwd])?;
            for ancestor in state.ancestors() {
                ensure!(
                    !ancestor.join(".git").try_exists()?,
                    "Session state must be outside all checkouts"
                );
            }
            for suffix in ["", "-wal", "-shm", "-journal"] {
                let path = state.join(format!("{DEFAULT_DB_FILENAME}{suffix}"));
                if path.try_exists()? {
                    chaldea_settings::handoff::open_regular(&path)?;
                }
            }
            let store = StateStore::open(
                &state,
                &[&cwd],
                DEFAULT_DB_FILENAME,
                matches!(action, SessionCommand::Register { .. }),
            )?;
            match action {
                SessionCommand::Register {
                    run_id,
                    task_id,
                    role,
                    surface,
                    handle,
                    pid,
                    keep_reason,
                    json: as_json,
                } => {
                    let row = register_session(
                        &store,
                        RegisterSession {
                            run_id,
                            task_id,
                            role: SessionRole::parse(&role)?,
                            surface: SessionSurface::parse(&surface)?,
                            handle,
                            pid,
                            pid_start_marker: None,
                            keep_reason,
                        },
                    )?;
                    if as_json {
                        println!("{}", serde_json::to_string(&row)?);
                    } else {
                        println!("registered {}", row.session_key);
                    }
                    return Ok(ExitCode::SUCCESS);
                }
                SessionCommand::Reconcile {
                    run_id,
                    task_id,
                    handle,
                    json: as_json,
                } => {
                    let updated = mark_reconciled(&store, &run_id, task_id, &handle)?;
                    if as_json {
                        println!(
                            "{}",
                            json!({"run_id": run_id, "task_id": task_id, "reconciled": updated})
                        );
                    } else {
                        println!("reconciled={updated}");
                    }
                    return Ok(ExitCode::SUCCESS);
                }
                SessionCommand::Sweep {
                    run_id,
                    task_id,
                    include_kept,
                    json: as_json,
                } => {
                    let report = sweep_sessions(
                        &store,
                        &run_id,
                        task_id,
                        include_kept,
                        &DefaultSessionCloser,
                    )?;
                    if as_json {
                        println!("{}", serde_json::to_string(&report)?);
                    } else {
                        println!(
                            "sweep closed={} unconfirmed={} skipped_kept={}",
                            report.closed, report.unconfirmed, report.skipped_kept
                        );
                    }
                    return Ok(if report.unconfirmed == 0 {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::FAILURE
                    });
                }
                SessionCommand::Check {
                    run_id,
                    final_gate,
                    json: as_json,
                } => {
                    let report = check_sessions(&store, &run_id, final_gate)?;
                    if as_json {
                        println!("{}", serde_json::to_string(&report)?);
                    } else if report.passed {
                        println!("PASS");
                    } else {
                        println!(
                            "FAIL open_completed={} unconfirmed={}",
                            report.open_completed_sessions, report.unconfirmed_exits
                        );
                    }
                    return Ok(if report.passed {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::FAILURE
                    });
                }
                SessionCommand::List {
                    run_id,
                    json: as_json,
                } => {
                    let rows = list_sessions(&store, run_id.as_deref())?;
                    if as_json {
                        println!("{}", serde_json::to_string(&rows)?);
                    } else {
                        println!("sessions={}", rows.len());
                    }
                    return Ok(ExitCode::SUCCESS);
                }
            }
        }
        Command::Slots {
            run_id,
            release,
            confirm_exit,
        } => {
            ensure!(
                release.is_some() == confirm_exit,
                "Confirm all associated exits"
            );
            let (store, _) = existing(&run_id)?;
            store.resource_slots(&run_id, release.as_deref())?
        }
        Command::Insights { run_id } => {
            let (store, run) = existing(&run_id)?;
            store.project_insights(&run)?
        }
        Command::Preflight {
            worktree,
            harness,
            role,
            check_auth,
            settings_global,
            settings_host,
        } => {
            let resources = chaldea_runtime::store::resource_preflight(
                &worktree,
                &role,
                settings_global.as_deref().zip(settings_host.as_deref()),
            )
            .unwrap_or_else(|err| json!({"ok":false, "reason":err.to_string()}));
            if settings_host.is_some() && resources["ok"] != true {
                println!(
                    "{:#}",
                    json!({"ok":false, "resources":resources, "preflight":[], "harness_skipped":"resources_blocked"})
                );
                return Ok(ExitCode::FAILURE);
            }
            let mut results = Vec::new();
            if harness == "claude" || harness == "all" {
                results.push(probe_claude_capabilities(&role, &worktree, check_auth));
            }
            if harness == "codex" || harness == "all" {
                results.push(probe_codex_capabilities(&role, &worktree, check_auth));
            }
            if harness == "agy" || (harness == "all" && resolve_binary("agy", None).is_some()) {
                results.push(probe_agy_capabilities(&role, &worktree, check_auth));
            }
            if harness == "omp" || (harness == "all" && resolve_binary("omp", None).is_some()) {
                results.push(probe_omp_capabilities(&role, &worktree, check_auth));
            }
            let ok = resources["ok"] == true && results.iter().all(|r| r.ok);
            println!(
                "{:#}",
                json!({"preflight": results, "resources": resources, "ok": ok})
            );
            return Ok(if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            });
        }
        Command::Start {
            worktree,
            repo_root,
            settings_global,
            settings_host,
            spec,
            run_id,
            budget_turns,
            budget_usd,
            deadline,
            budget_active,
            worker_timeout,
            worker_max_time,
            budget_tokens,
            budget_retries,
            owner_id: owner,
            agents_md,
            manager,
        } => {
            let id = run_id
                .filter(|id| !id.is_empty())
                .unwrap_or_else(|| format!("run-{}", &Uuid::new_v4().simple().to_string()[..12]));
            validate_run_id(&id)?;
            let worktree = worktree.canonicalize()?;
            let common = resolve_git_common_root(&worktree);
            let repo_root = repo_root
                .as_deref()
                .or(common.as_deref())
                .unwrap_or(&worktree);
            let mut forbidden = vec![repo_root, &worktree];
            forbidden.extend(common.as_deref());
            let specs = load_task_specs(&spec)?;
            let snap = snapshot_worktree(&worktree)?;
            ensure!(
                snap.git_ok,
                "Worktree is not a valid git checkout: {}",
                worktree.display()
            );
            let store = StateStore::new(&state_dir, &forbidden)?;
            let entry = store.entry_lock(&id)?;
            let supervisor = if let Some(path) = agents_md {
                _manager_lock = store.manager_lock(&id)?;
                Some(manager.supervisor(&store, &path, &worktree, &snap.rev_id)?)
            } else {
                None
            };
            let owner = owner_id(owner);
            let run = store.create_limited_run(
                &id,
                repo_root,
                &worktree,
                &snap.rev_id,
                &specs,
                budget_turns,
                budget_usd,
                &owner,
                settings_global.as_deref().zip(settings_host.as_deref()),
                RunLimits {
                    deadline_secs: deadline,
                    active_secs: budget_active,
                    worker_timeout_secs: worker_timeout,
                    worker_max_time_secs: worker_max_time,
                    tokens: budget_tokens,
                    retries: budget_retries,
                },
            )?;
            drop(entry);
            if let Some(supervisor) = supervisor {
                run_manager(&store, supervisor, &id, &owner, None)?
            } else {
                json!({"run_id": run.run_id, "owner_epoch": run.owner_epoch, "base_rev": run.base_rev,
                       "state_dir": store.state_dir, "task_count": specs.len()})
            }
        }
        Command::Status {
            run_id,
            no_orca_probe,
            json,
        } => {
            let (store, _) = existing(&run_id)?;
            let snapshot = observe_run_snapshot(&store, &run_id, !no_orca_probe, None)?;
            if !json {
                print_status(&store, &run_id, &snapshot)?;
                return Ok(ExitCode::SUCCESS);
            }
            snapshot
        }
        Command::WaitFor {
            run_id,
            task_id,
            kind,
            event_id,
        } => {
            let (store, _) = existing(&run_id)?;
            let _entry = store.entry_lock(&run_id)?;
            let _lease = store.manager_lock(&run_id)?;
            let changed = store.await_event(&run_id, task_id, &kind, &event_id)?;
            json!({"changed": changed})
        }
        Command::Signal {
            run_id,
            task_id,
            event_id,
        } => {
            let (store, _) = existing(&run_id)?;
            let changed = store.signal_event(&run_id, task_id, &event_id)?;
            json!({"changed": changed})
        }
        Command::Decisions { run_id, json } => {
            let (store, _) = existing(&run_id)?;
            let summary = build_decision_summary(&store, &run_id)?;
            if !json {
                println!("{}", format_decision_table(&summary));
                return Ok(ExitCode::SUCCESS);
            }
            summary
        }
        Command::Decide {
            run_id,
            task_id,
            decision_id,
            approve,
            note,
            ..
        } => {
            let (store, _) = existing(&run_id)?;
            let decision = store.resolve_decision(&run_id, task_id, decision_id, approve, &note)?;
            json!({"decision_id": decision.decision_id, "task_id": decision.task_id,
                   "status": decision.status, "note": decision.resolution_note})
        }
        Command::Cancel { run_id } => {
            let (store, _) = existing(&run_id)?;
            let run = store.cancel_run(&run_id)?;
            json!({"run_id": run.run_id, "status": run.status})
        }
        Command::ExportTrace { run_id, output } => {
            let (store, _) = existing(&run_id)?;
            let path = write_runtime_trace(&store, &run_id, &output, None)?;
            json!({"run_id": run_id, "trace_path": path})
        }
        Command::OrcaAttach { run_id } => {
            let (store, _) = existing(&run_id)?;
            attach_orca(&store, &run_id)?
        }
        Command::OrcaDetach { run_id } => {
            let (store, _) = existing(&run_id)?;
            detach_orca(&store, &run_id)?
        }
        Command::Resume {
            run_id,
            agents_md,
            owner_id: owner,
            max_steps,
            manager,
        } => {
            let (store, run) = existing(&run_id)?;
            ensure!(
                !store.is_workflow(&run_id)?,
                "Use the original handoff or workflow command with --resume-only"
            );
            _manager_lock = store.manager_lock(&run_id)?;
            let supervisor = manager.supervisor(
                &store,
                &agents_md,
                Path::new(&run.worktree_path),
                &run.base_rev,
            )?;
            run_manager(
                &store,
                supervisor,
                &run_id,
                &owner_id(owner),
                (!manager.watch).then_some(max_steps),
            )?
        }
    };
    println!("{output:#}");
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    const POLICY: &str = "<!-- chaldea-harness:start -->\n\
        - coordinator: codex · gpt-5 · high\n\
        - worker light: claude · haiku · low\n\
        - worker standard: claude · sonnet · medium\n\
        - worker hard: claude · opus · high\n\
        - reviewer: codex · gpt-5 · high\n\
        - approval: auto\n\
        <!-- chaldea-harness:end -->\n";

    #[test]
    fn watch_start_requires_policy_and_sets_only_opted_in_limits() {
        let start = ["cli", "start", "--worktree", ".", "--spec", "tasks.json"];
        let parse =
            |args: &[&str]| Cli::try_parse_from(start.into_iter().chain(args.iter().copied()));
        assert!(matches!(
            parse(&[]).unwrap().command,
            Command::Start { deadline: None, manager, .. } if !manager.watch
        ));
        assert!(parse(&["--watch"]).is_err());
        assert!(parse(&["--worker-max-time", "2m"]).is_err());
        assert!(parse(&["--worker-timeout", "0s"]).is_err());
        assert!(parse(&["--agents-md", "policy.md"]).is_err());
        assert!(matches!(
            parse(&["--watch", "--agents-md", "policy.md"]).unwrap().command,
            Command::Start { deadline: Some(86400), manager, .. } if manager.watch
        ));
        assert!(matches!(
            parse(&[
                "--watch",
                "--agents-md",
                "policy.md",
                "--deadline",
                "24h",
                "--budget-active",
                "1h",
                "--worker-timeout",
                "5m",
                "--worker-max-time",
                "20m",
                "--budget-tokens",
                "100000",
                "--budget-retries",
                "2",
                "--budget-turns",
                "8",
                "--budget-usd",
                "3",
            ])
            .unwrap()
            .command,
            Command::Start {
                deadline: Some(86400),
                budget_active: Some(3600),
                worker_timeout: Some(300),
                worker_max_time: Some(1200),
                budget_tokens: Some(100000),
                budget_retries: Some(2),
                budget_turns: 8,
                budget_usd: 3.0,
                ..
            }
        ));
        assert!(matches!(
            parse(&[
                "--deadline",
                "2m",
                "--budget-active",
                "15s",
                "--budget-retries",
                "0"
            ])
            .unwrap()
            .command,
            Command::Start {
                deadline: Some(120),
                budget_active: Some(15),
                budget_retries: Some(0),
                ..
            }
        ));
        assert!(matches!(
            parse(&["--watch", "--agents-md", "policy.md", "--deadline", "365d"])
                .unwrap()
                .command,
            Command::Start {
                deadline: Some(31_536_000),
                ..
            }
        ));
        for bad in [
            "",
            "0s",
            "1",
            "s",
            "+1h",
            "1.5m",
            "1h2m",
            "1H",
            "é",
            "366d",
            "9223372036854775807d",
        ] {
            assert!(parse(&["--deadline", bad]).is_err(), "{bad:?}");
        }
        assert!(parse(&["--budget-active", "0m"]).is_err());
        assert!(parse(&["--budget-tokens", "0"]).is_err());
        assert!(parse(&["--budget-retries=-1"]).is_err());
    }

    #[test]
    fn resume_watch_excludes_explicit_step_limits() {
        let resume = ["cli", "resume", "--run-id", "r", "--agents-md", "policy.md"];
        let parse =
            |args: &[&str]| Cli::try_parse_from(resume.into_iter().chain(args.iter().copied()));
        assert!(matches!(
            parse(&["--watch"]).unwrap().command,
            Command::Resume { manager, .. } if manager.watch
        ));
        assert!(parse(&["--watch", "--max-steps", "20"]).is_err());
        assert!(matches!(
            parse(&["--max-steps", "0"]).unwrap().command,
            Command::Resume { max_steps: 0, manager, .. } if !manager.watch
        ));
    }

    #[test]
    fn baseline_policy_rejects_parent_aliases_and_redirected_components() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let repo = tmp.path().join("repo");
        let outside = tmp.path().join("outside");
        fs::create_dir_all(repo.join("subdir"))?;
        fs::create_dir(&outside)?;
        let external = outside.join("AGENTS.md");
        fs::write(&external, POLICY)?;
        let load = |path: &Path| load_baseline_policy(path, &repo, "head:hash", "standard");
        assert_eq!(load(&external)?.worker.harness, "claude");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&external, repo.join("AGENTS.md"))?;
            std::os::unix::fs::symlink(&outside, repo.join("linked"))?;
            assert!(load(&repo.join("AGENTS.md"))
                .unwrap_err()
                .is::<PolicyParseError>());
        }
        #[cfg(windows)]
        {
            fs::write(repo.join("AGENTS.md"), POLICY)?;
            let out = process::Command::new("cmd.exe")
                .current_dir(&repo)
                .args(["/D", "/C", "mklink", "/J", "linked", r"..\outside"])
                .output()?;
            ensure!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        let alias = load(&repo.join("subdir/../AGENTS.md")).unwrap_err();
        assert!(alias.to_string().contains("parent traversal"));
        let redirect = load(&repo.join("linked/AGENTS.md")).unwrap_err();
        assert!(redirect.to_string().contains("redirected worktree policy"));
        Ok(())
    }

    #[test]
    fn r1_08_baseline_policy_refuses_dirty_worktree_agents_md() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let repo = tmp.path();
        let policy = repo.join("AGENTS.md");
        let git = |args: &[&str]| -> Result<String> {
            let out = git_command().args(args).current_dir(repo).output()?;
            ensure!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            Ok(String::from_utf8(out.stdout)?.trim().to_owned())
        };
        git(&["init"])?;
        let commit = || -> Result<()> {
            git(&["add", "AGENTS.md"])?;
            git(&[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.org",
                "-c",
                "commit.gpgSign=false",
                "commit",
                "-m",
                "policy",
            ])?;
            Ok(())
        };
        fs::write(&policy, POLICY)?;
        commit()?;
        let rev = format!("{}:0000", git(&["rev-parse", "HEAD"])?);
        let load = || load_baseline_policy(&policy, repo, &rev, "standard");
        assert_eq!(load()?.worker.harness, "claude");
        fs::write(&policy, "tampered\n")?;
        let error = load().unwrap_err();
        assert!(error.is::<PolicyParseError>());
        assert!(error.to_string().contains("dirty worktree policy file"));
        fs::write(&policy, POLICY.replace("claude", "agy"))?;
        commit()?;
        assert_eq!(load()?.worker.harness, "claude");
        Ok(())
    }

    #[test]
    fn task_list_accepts_defaults_and_rejects_empty_specs() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let spec = tmp.path().join("spec.json");
        fs::write(
            &spec,
            r#"[{"title":"A","spec":"a"},{"title":"B","spec":"b","task_id":"4","depends_on":["1"],"dod_commands":[["tool",42]]}]"#,
        )?;
        let tasks = load_task_specs(&spec)?;
        assert_eq!(tasks[0].task_id, 1);
        assert!(tasks[0].allowed_paths.is_empty() && tasks[0].dod_commands.is_empty());
        assert_eq!(tasks[1].task_id, 4);
        assert_eq!(tasks[1].depends_on, [1]);
        assert_eq!(tasks[1].dod_commands[0], ["tool", "42"]);
        for invalid in ["[]", "{}", r#"{"tasks":[]}"#] {
            fs::write(&spec, invalid)?;
            assert!(load_task_specs(&spec).is_err());
        }
        Ok(())
    }
}
