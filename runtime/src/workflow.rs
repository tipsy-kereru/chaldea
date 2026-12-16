//! One coordinator request owns one bounded run. Only the manager process takes
//! the lease; the launcher waits for its receipt, never for a model turn.
mod plan;

use super::{load_baseline_policy, owner_id, ManagerOptions};
use anyhow::{bail, ensure, Context, Result};
use chaldea_runtime::{
    disk_gate::snapshot_worktree,
    models::{RunRecord, RunStatus},
    orca_bridge::observe_run_snapshot,
    store::{resolve_git_common_root, validate_state_dir, StateStore, WorkflowApproval},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
};

#[derive(clap::Args)]
pub(super) struct Options {
    #[arg(long)]
    worktree: PathBuf,
    /// Trusted coordinator plan, outside the worktree
    #[arg(long)]
    plan: PathBuf,
    #[arg(long)]
    agents_md: PathBuf,
    /// Never create a run (for an explicitly authorized startup job)
    #[arg(long)]
    resume_only: bool,
    /// Stay attached to a host process supervisor instead of detaching
    #[arg(long)]
    foreground: bool,
    #[arg(long)]
    check_auth: bool,
    #[arg(long, requires = "settings_host")]
    settings_global: Option<PathBuf>,
    #[arg(long, requires = "settings_global")]
    settings_host: Option<PathBuf>,
}

pub(super) fn launch(options: Options, state_dir: &Path) -> Result<ExitCode> {
    if options.foreground {
        if let Err(error) = supervise(options, state_dir) {
            // The detached launcher has a single response pipe, not the caller's terminal.
            let _ = writeln!(io::stdout(), "{}", json!({"error":format!("{error:#}")}));
            return Err(error);
        }
        return Ok(ExitCode::SUCCESS);
    }
    let mut cmd = Command::new(env::current_exe()?);
    cmd.args(env::args_os().skip(1))
        .arg("--foreground")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: setsid is async-signal-safe and runs before exec in the new child.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::{io::AsRawHandle, process::CommandExt};
        use windows_sys::Win32::{
            Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE},
            System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW},
        };
        // Replacing stdio alone still passes inheritable copies of the caller's
        // pipes to CreateProcess, delaying EOF until the manager exits.
        for handle in [
            io::stdin().as_raw_handle(),
            io::stdout().as_raw_handle(),
            io::stderr().as_raw_handle(),
        ] {
            // SAFETY: the CLI owns its standard handles until process exit.
            if !handle.is_null()
                && handle != INVALID_HANDLE_VALUE
                && unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) } == 0
            {
                return Err(io::Error::last_os_error()).context("Cannot detach caller's stream");
            }
        }
        // A hidden console also keeps every Git/DoD child from opening its own.
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().context("Cannot launch workflow manager")?;
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut line)?;
    if line.is_empty() {
        bail!("Workflow manager exited before handoff: {}", child.wait()?);
    }
    let response: Value = serde_json::from_str(&line)?;
    if let Some(reason) = response["error"].as_str() {
        child.wait()?;
        bail!("{reason}");
    }
    if matches!(response["action"].as_str(), Some("attached" | "stopped")) {
        ensure!(
            child.wait()?.success(),
            "Failed to observe existing workflow"
        );
    }
    print!("{line}");
    Ok(ExitCode::SUCCESS)
}

fn report_path(store: &StateStore, run: &RunRecord) -> PathBuf {
    store
        .state_dir
        .join(format!("{}-{}.json", run.run_id, run.owner_epoch))
}

fn acknowledge(store: &StateStore, run: &RunRecord, action: &str) -> Result<()> {
    let response = json!({"action":action, "run_id":run.run_id, "owner_epoch":run.owner_epoch,
        "owner_id":run.owner_id, "status":run.status, "state_dir":store.state_dir,
        "report":report_path(store,run)});
    writeln!(io::stdout(), "{response}")?;
    io::stdout().flush()?;
    Ok(())
}

fn supervise(options: Options, state_dir: &Path) -> Result<()> {
    let tree = validate_state_dir(&options.worktree, &[])?;
    let repo = resolve_git_common_root(&tree).context("Expected a Git worktree")?;
    let plan_path = validate_state_dir(&options.plan, &[&tree, &repo])?;
    ensure!(plan_path.is_file(), "Expected a regular coordinator plan");
    const MAX_PLAN: u64 = 1024 * 1024;
    let mut bytes = Vec::new();
    fs::File::open(plan_path)?
        .take(MAX_PLAN + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= MAX_PLAN as usize,
        "Workflow plan exceeds 1 MiB"
    );
    let plan = plan::parse(&bytes)?;
    let snapshot = snapshot_worktree(&tree)?;
    ensure!(
        snapshot.git_ok && snapshot.head_sha == plan.head,
        "Workflow HEAD differs from approved baseline"
    );
    let policy = load_baseline_policy(
        &options.agents_md,
        &tree,
        &snapshot.rev_id,
        &plan.worker_tier,
    )?;
    ensure!(
        policy.approval == "auto",
        "Workflow requires explicit unattended approval: auto"
    );
    let settings = options
        .settings_global
        .as_deref()
        .zip(options.settings_host.as_deref());
    let id = format!(
        "wf-{:x}",
        Sha256::digest(serde_json::to_vec(&(&tree, &plan.key))?)
    );
    let mut hash = Sha256::new();
    hash.update(Sha256::digest(&bytes));
    hash.update(serde_json::to_vec(&(
        &policy,
        settings,
        options.check_auth,
    ))?);
    let fingerprint = format!("{:x}", hash.finalize());
    let (store, _wal) = StateStore::open_workflow(state_dir, &[&tree, &repo], options.resume_only)
        .context("Cannot open workflow state")?;
    let owner = owner_id(None);
    let entry = store
        .entry_lock(&id)
        .context("Cannot serialize workflow handoff")?;
    let (run, created) = store
        .admit_run(
            &id,
            &repo,
            &tree,
            &snapshot.rev_id,
            &plan.tasks,
            plan.budget_turns,
            plan.budget_usd,
            &owner,
            settings,
            plan.limits,
            Some(WorkflowApproval {
                sha256: &fingerprint,
                resume_only: options.resume_only,
                clean_baseline: snapshot.changed_paths.is_empty(),
            }),
        )
        .context("Cannot admit workflow")?;
    let stopped = matches!(
        run.status,
        RunStatus::Completed | RunStatus::Cancelled | RunStatus::Escalated
    ) || !store.limit_status(&id)?["stop_reason"].is_null();
    if stopped && !store.needs_reconciliation(&id)? {
        return acknowledge(&store, &run, "stopped");
    }
    let _lock = match store.manager_lock(&id) {
        Ok(lock) => lock,
        Err(_) if store.manager_present(&id)? => {
            return acknowledge(
                &store,
                &store.get_run(&id)?,
                if stopped { "stopped" } else { "attached" },
            );
        }
        Err(e) => return Err(e),
    };
    let manager = ManagerOptions {
        watch: true,
        worker_tier: plan.worker_tier,
        stability_seconds: 5.0,
        check_auth: options.check_auth,
    };
    let mut supervisor = manager.with_policy(&store, policy)?;
    supervisor.bind_metric_tasks(&id, plan.metric_tasks);
    supervisor.bind_knowledge(&id, plan.knowledge);
    let recovery = supervisor
        .resume_watch(&id, &owner)
        .context("Cannot reconcile workflow")?;
    let current = store.get_run(&id)?;
    let mut report = json!({"run_id":id, "epoch":recovery.epoch, "reconcile_notes":recovery.notes});
    // A stop forbids new work, not accounting for children of a crashed manager.
    let result = if stopped {
        Ok(())
    } else {
        acknowledge(
            &store,
            &current,
            if created { "started" } else { "resumed" },
        )?;
        drop(entry);
        supervisor
            .watch(&id, recovery.epoch)
            .map(|tick| report["notes"] = json!(tick.notes))
    };
    if let Err(error) = &result {
        report["error"] = format!("{error:#}").into();
    }
    report["final_snapshot"] = observe_run_snapshot(&store, &id, false, None)?;
    let mut file = tempfile::NamedTempFile::new_in(&store.state_dir)?;
    serde_json::to_writer(&mut file, &report)?;
    file.persist_noclobber(report_path(&store, &current))?;
    if stopped {
        acknowledge(&store, &current, "stopped")?;
    }
    result
}
