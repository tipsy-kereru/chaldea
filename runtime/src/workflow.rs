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
use chaldea_settings::handoff::{
    approved_policy, binding_path, disjoint, load, managed_home, open_regular, scoped_binding,
    Binding,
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

#[derive(clap::Args)]
pub(super) struct Handoff {
    /// Absolute root of the approved Git worktree
    #[arg(long)]
    worktree: PathBuf,
    /// Run this private plan; omit to print the verified binding without starting anything
    #[arg(long)]
    key: Option<String>,
    /// Never create a run
    #[arg(long, requires = "key")]
    resume_only: bool,
    /// Stay attached to a host process supervisor instead of detaching
    #[arg(long, requires = "key")]
    foreground: bool,
}

enum Source<'a> {
    Workflow {
        bin: &'a Path,
        options: &'a Options,
    },
    Bound {
        bin: &'a Path,
        binding: &'a Binding,
        key: &'a str,
    },
}

fn absent(path: &Path) -> bool {
    matches!(fs::symlink_metadata(path), Err(e) if e.kind() == io::ErrorKind::NotFound)
}

fn check_install_locks(bin: &Path) -> Result<()> {
    if let Some(home) = managed_home(bin) {
        for name in [".caldea-install.lock", ".chaldea-install.lock"] {
            ensure!(
                absent(&home.join(name)),
                "Workflow installation locked or unreadable"
            );
        }
    }
    Ok(())
}

impl Source<'_> {
    fn check_registration(&self, tree: &Path) -> Result<()> {
        let (bin, expected) = match self {
            Self::Workflow { bin, .. } => (*bin, None),
            Self::Bound { bin, binding, .. } => (*bin, Some(*binding)),
        };
        if managed_home(bin).is_some() {
            // Direct workflow state is not engine-bound. Only a registered
            // handoff may admit or resume work in the shared namespace.
            if expected.is_none() {
                ensure!(chaldea_settings::handoff::versioned_home(bin)?.is_none(),
                    "Managed engines require a registered handoff; keep direct workflow on a separate standalone installation");
            }
            ensure!(
                scoped_binding(bin, tree)?.as_ref() == expected,
                "Workflow registration changed or requires handoff"
            );
            check_install_locks(bin)?;
        } else if expected.is_none() {
            ensure!(
                absent(&binding_path(bin, tree)?),
                "Registered or unreadable workflow binding: use handoff"
            );
        }
        Ok(())
    }
}

fn check_common_root(bin: &Path, binding: &Binding, repo: &Path) -> Result<()> {
    for dir in [bin, &binding.host]
        .into_iter()
        .chain(binding.config.settings_global.as_deref())
        .chain(binding.config.settings_host.as_deref())
    {
        disjoint(dir, repo)?;
    }
    Ok(())
}

pub(super) fn handoff(options: Handoff) -> Result<ExitCode> {
    ensure!(
        options.worktree.is_absolute(),
        "Expected absolute --worktree"
    );
    if let Some(key) = &options.key {
        plan::validate_key(key)?;
    }
    let exe = env::current_exe()?;
    ensure!(
        exe.ends_with(format!("chaldea-runtime{}", env::consts::EXE_SUFFIX)),
        "Expected the installed runtime"
    );
    let bin = exe.parent().context("Missing runtime directory")?;
    check_install_locks(bin)?;
    let binding = load(bin, &options.worktree)?;
    check_install_locks(bin)?;
    let tree = &binding.config.worktree;
    let Some(key) = options.key else {
        // Linked worktrees can share a worker-writable root outside this checkout.
        // Establish isolation before the coordinator writes a private plan.
        let git = tree.join(".git");
        if git.is_file() || git.join("commondir").try_exists()? {
            let repo = resolve_git_common_root(tree).context("Cannot resolve Git common root")?;
            check_common_root(bin, &binding, &repo)?;
        }
        println!("{}", serde_json::to_string(&binding)?);
        return Ok(ExitCode::SUCCESS);
    };
    launch_manager(options.foreground, || {
        supervise(
            &binding.host.join("state"),
            tree,
            &binding.host.join("plans").join(format!("{key}.json")),
            Source::Bound {
                bin,
                binding: &binding,
                key: &key,
            },
            options.resume_only,
        )
    })
}

pub(super) fn launch(options: Options, state_dir: &Path) -> Result<ExitCode> {
    launch_manager(options.foreground, || {
        let exe = env::current_exe()?;
        supervise(
            state_dir,
            &options.worktree,
            &options.plan,
            Source::Workflow {
                bin: exe.parent().context("Missing runtime directory")?,
                options: &options,
            },
            options.resume_only,
        )
    })
}

fn launch_manager(foreground: bool, run: impl FnOnce() -> Result<()>) -> Result<ExitCode> {
    if foreground {
        if let Err(error) = run() {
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

#[derive(clap::Args)]
pub(super) struct Archive {
    #[arg(long)]
    runtime_dir: PathBuf,
    /// Verified original engine backup if the registration already changed versions
    #[arg(long)]
    original_runtime_dir: Option<PathBuf>,
    #[arg(long)]
    worktree: PathBuf,
    #[arg(long)]
    key: String,
    /// Exact run whose descendants have stopped and unknown effects the operator accepts
    #[arg(long)]
    accept_unknown_for: String,
}

fn read_plan(file: fs::File) -> Result<(Vec<u8>, plan::Plan)> {
    const MAX_PLAN: u64 = 1024 * 1024;
    let mut bytes = Vec::new();
    file.take(MAX_PLAN + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= MAX_PLAN as usize,
        "Workflow plan exceeds 1 MiB"
    );
    let plan = plan::parse(&bytes)?;
    Ok((bytes, plan))
}

fn identity(
    tree: &Path,
    key: &str,
    bytes: &[u8],
    binding: Option<&Binding>,
    policy: &super::RuntimePolicy,
    settings: Option<(&Path, &Path)>,
    check_auth: bool,
) -> Result<(String, String)> {
    let id = format!("wf-{:x}", Sha256::digest(serde_json::to_vec(&(tree, key))?));
    let mut hash = Sha256::new();
    if let Some(binding) = binding {
        hash.update(b"chaldea-handoff-v1");
        hash.update(serde_json::to_vec(binding)?);
    }
    hash.update(Sha256::digest(bytes));
    hash.update(serde_json::to_vec(&(policy, settings, check_auth))?);
    Ok((id, format!("{:x}", hash.finalize())))
}

// Match the installer's exclusive directory protocol, including legacy installers.
struct InstallLock(PathBuf);

impl Drop for InstallLock {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir(&self.0) {
            eprintln!("Inspect installer lock {}: {error}", self.0.display());
        }
    }
}

fn lock_registration(bin: &Path) -> Result<Vec<InstallLock>> {
    let mut held = Vec::new();
    for root in std::iter::once(bin).chain(chaldea_settings::handoff::versioned_home(bin)?) {
        for name in [".caldea-install.lock", ".chaldea-install.lock"] {
            let path = root.join(name);
            fs::create_dir(&path).context("Cannot lock workflow installation")?;
            held.push(InstallLock(path));
        }
    }
    Ok(held)
}

pub(super) fn archive(options: Archive) -> Result<ExitCode> {
    use chaldea_settings::handoff::load_for_archive;
    let bin = &options.runtime_dir;
    ensure!(
        bin.is_absolute() && options.worktree.is_absolute(),
        "Expected absolute roots"
    );
    plan::validate_key(&options.key)?;
    check_install_locks(bin)?;
    let binding = load_for_archive(bin, &options.worktree)?;
    let config = &binding.config;
    let tree = validate_state_dir(&config.worktree, &[])?;
    let repo = resolve_git_common_root(&tree).context("Expected a Git worktree")?;
    check_common_root(bin, &binding, &repo)?;
    let original = options
        .original_runtime_dir
        .as_deref()
        .map(|dir| -> Result<Binding> {
            ensure!(
                dir.is_absolute(),
                "Expected absolute original engine directory"
            );
            let previous = load_for_archive(dir, &tree)?;
            check_common_root(dir, &previous, &repo)?;
            ensure!(
                previous.host == binding.host
                    && previous.config == binding.config
                    && previous.policy_sha256 == binding.policy_sha256,
                "Original workflow authority differs from the current registration"
            );
            Ok(previous)
        })
        .transpose()?;
    let path = binding
        .host
        .join("plans")
        .join(format!("{}.json", options.key));
    let (bytes, plan) = read_plan(open_regular(&path)?)?;
    plan.validate_handoff(&options.key, config)?;
    let policy = approved_policy(&binding, &plan.worker_tier)?;
    let settings = config
        .settings_global
        .as_deref()
        .zip(config.settings_host.as_deref());
    let (id, fingerprint) = identity(
        &tree,
        &plan.key,
        &bytes,
        Some(original.as_ref().unwrap_or(&binding)),
        &policy,
        settings,
        false,
    )?;
    ensure!(
        id == options.accept_unknown_for,
        "Wrong cancellation target"
    );
    let (store, _wal) =
        StateStore::open_workflow(&binding.host.join("state"), &[&tree, &repo], true)?;
    let _entry = store.entry_lock(&id)?;
    let _installation = lock_registration(bin)?;
    let (run, _) = store.admit_run(
        &id,
        &repo,
        &tree,
        "",
        &plan.tasks,
        plan.budget_turns,
        plan.budget_usd,
        &owner_id(None),
        settings,
        plan.limits,
        Some(WorkflowApproval {
            sha256: &fingerprint,
            resume_only: true,
            clean_baseline: false,
        }),
    )?;
    ensure!(
        run.base_rev.split_once(':').map(|v| v.0) == Some(plan.head.as_str()),
        "Wrong approved baseline"
    );
    let receipt = store.archive_cancelled(&run, &fingerprint, || {
        ensure!(
            load_for_archive(bin, &tree)? == binding && read_plan(open_regular(&path)?)?.0 == bytes,
            "Registration or plan changed during recovery"
        );
        if let (Some(dir), Some(previous)) = (&options.original_runtime_dir, &original) {
            ensure!(
                load_for_archive(dir, &tree)? == *previous,
                "Original engine backup changed"
            );
        }
        Ok(())
    })?;
    println!("{receipt}");
    Ok(ExitCode::SUCCESS)
}

fn supervise(
    state_dir: &Path,
    worktree: &Path,
    plan_path: &Path,
    source: Source<'_>,
    resume_only: bool,
) -> Result<()> {
    let tree = validate_state_dir(worktree, &[])?;
    let repo = resolve_git_common_root(&tree).context("Expected a Git worktree")?;
    let file = match &source {
        Source::Workflow { .. } => {
            ensure!(
                tree.join(".git").try_exists()?,
                "Expected a Git worktree root"
            );
            source.check_registration(&tree)?;
            let path = validate_state_dir(plan_path, &[&tree, &repo])?;
            ensure!(path.is_file(), "Expected a regular coordinator plan");
            fs::File::open(path)?
        }
        Source::Bound { bin, binding, .. } => {
            check_common_root(bin, binding, &repo)?;
            open_regular(plan_path)?
        }
    };
    let (bytes, plan) = read_plan(file)?;
    if let Source::Bound { binding, key, .. } = &source {
        plan.validate_handoff(key, &binding.config)?;
    }
    let snapshot = snapshot_worktree(&tree)?;
    ensure!(
        snapshot.git_ok && snapshot.head_sha == plan.head,
        "Workflow HEAD differs from approved baseline"
    );
    let (policy, settings, check_auth) = match source {
        Source::Workflow { options, .. } => (
            load_baseline_policy(
                &options.agents_md,
                &tree,
                &snapshot.rev_id,
                &plan.worker_tier,
            )?,
            options
                .settings_global
                .as_deref()
                .zip(options.settings_host.as_deref()),
            options.check_auth,
        ),
        Source::Bound { binding, .. } => {
            let config = &binding.config;
            (
                approved_policy(binding, &plan.worker_tier)?,
                config
                    .settings_global
                    .as_deref()
                    .zip(config.settings_host.as_deref()),
                false,
            )
        }
    };
    ensure!(
        policy.approval == "auto",
        "Workflow requires explicit unattended approval: auto"
    );
    let binding = match source {
        Source::Bound { binding, .. } => Some(binding),
        Source::Workflow { .. } => None,
    };
    let (id, fingerprint) = identity(
        &tree, &plan.key, &bytes, binding, &policy, settings, check_auth,
    )?;
    let (store, _wal) = StateStore::open_workflow(state_dir, &[&tree, &repo], resume_only)
        .context("Cannot open workflow state")?;
    let owner = owner_id(None);
    let entry = store
        .entry_lock(&id)
        .context("Cannot serialize workflow handoff")?;
    // The entry lock can block while a different engine is being registered.
    source.check_registration(&tree)?;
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
                resume_only,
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
        check_auth,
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
