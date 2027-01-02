//! Exercise the detached CLI and its real manager lock, never an installed provider.
use anyhow::{ensure, Context, Result};
use chaldea_runtime::{
    adapters::resolve_binary,
    disk_gate::git_command,
    models::{ActionKind, DeliveryOptions, DeliveryOutcome, RunRecord, RunStatus, TaskStatus},
    process_fence::get_process_start_marker,
    session_ledger::{
        mark_reconciled, register_session, RegisterSession, SessionRole, SessionSurface,
    },
    store::{StateStore, DEFAULT_DB_FILENAME},
};
use chaldea_settings::handoff::{
    binding_path, encode, ensure_engine_scope, prepare, registered_engine, Binding,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{PoisonError, RwLock, RwLockReadGuard},
    thread,
    time::{Duration, Instant},
};
use tempfile::{NamedTempFile, TempDir};

// Unregistered bindings stop at preflight, before scheduling or resolving a binary.
const POLICY: &str = "<!-- chaldea-harness:start -->\n\
    - coordinator: offline · coordinator · high\n\
    - worker light: offline · light · low\n\
    - worker standard: offline · standard · medium\n\
    - worker hard: offline · hard · high\n\
    - reviewer: offline · reviewer · high\n\
    - approval: auto\n\
    <!-- chaldea-harness:end -->\n";

fn success(cmd: &mut Command) -> Result<Value> {
    let out = cmd.output()?;
    ensure!(
        out.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(serde_json::from_slice(&out.stdout)?)
}

fn refused(cmd: &mut Command) -> Result<()> {
    let out = cmd.output()?;
    assert_eq!(out.status.code(), Some(1), "{cmd:?}: {out:?}");
    Ok(())
}

// Keep Windows process launches and debug-binary hashing out of the timed offline runs.
static WORKFLOWS: RwLock<()> = RwLock::new(());

struct Fixture {
    root: TempDir,
    approved: Value,
    state: &'static str,
    _shared: Option<RwLockReadGuard<'static, ()>>,
}

impl Fixture {
    fn new(policy: &str) -> Result<Self> {
        let shared =
            cfg!(windows).then(|| WORKFLOWS.read().unwrap_or_else(PoisonError::into_inner));
        Self::setup(policy, shared)
    }

    fn setup(policy: &str, shared: Option<RwLockReadGuard<'static, ()>>) -> Result<Self> {
        let root = tempfile::tempdir()?;
        let repo = root.path().join("repo");
        fs::create_dir(&repo)?;
        let git = |args: &[&str]| -> Result<String> {
            let out = git_command()
                .current_dir(&repo)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", root.path().join("no-global-config"))
                .args(args)
                .output()?;
            ensure!(out.status.success(), "git {args:?}: {out:?}");
            Ok(String::from_utf8(out.stdout)?.trim().into())
        };
        git(&["init", "--template="])?;
        fs::write(repo.join("AGENTS.md"), policy)?;
        fs::write(
            repo.join("calc.rs"),
            "fn add(a: i32, b: i32) -> i32 { a - b }\n",
        )?;
        git(&["add", "AGENTS.md", "calc.rs"])?;
        git(&[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.org",
            "commit",
            "-m",
            "baseline",
        ])?;
        let approved = json!({
            "kind":"execute", "key":"issue-42", "head":git(&["rev-parse", "HEAD"])?,
            "worker_tier":"standard", "budget_turns":6, "budget_usd":2.0, "deadline":"2m",
            "tasks":[
                {"title":"Fix", "spec":"Fix addition", "allowed_paths":["calc.rs"],
                 "dod_commands":[["git","diff","--check"]]},
                {"title":"Document", "spec":"Document addition", "allowed_paths":["usage.md"],
                 "dod_commands":[["git","diff","--check"]], "depends_on":[1]}
            ]
        });
        let plan = NamedTempFile::new_in(root.path())?;
        serde_json::to_writer(plan.as_file(), &approved)?;
        plan.persist_noclobber(root.path().join("plan.json"))?;
        Ok(Self {
            root,
            approved,
            state: "state",
            _shared: shared,
        })
    }

    fn install_handoff(&mut self) -> Result<(PathBuf, Binding)> {
        let root = self.root.path().canonicalize()?;
        let bin = root.join("bin");
        let host = root.join("private");
        self.state = "private/state";
        fs::create_dir(&bin)?;
        fs::create_dir(&host)?;
        fs::create_dir(host.join("plans"))?;
        fs::create_dir(host.join("state"))?;
        fs::create_dir(root.join("global"))?;
        fs::create_dir(root.join("machine"))?;
        fs::write(host.join("AGENTS.md"), POLICY)?;
        fs::write(
            host.join("workflow.json"),
            serde_json::to_vec(&json!({
                "worktree": root.join("repo"),
                "budget_turns": 6, "budget_usd": 2.0, "budget_retries": 0, "deadline_secs": 120,
                "settings_global": root.join("global"), "settings_host": root.join("machine"),
            }))?,
        )?;
        self.approved["budget_retries"] = json!(0);
        fs::write(
            host.join("plans/issue-42.json"),
            serde_json::to_vec(&self.approved)?,
        )?;
        let source = Path::new(env!("CARGO_BIN_EXE_chaldea-runtime"));
        let exe = bin.join(source.file_name().unwrap());
        fs::copy(source, &exe)?;
        let mut hash = Sha256::new();
        std::io::copy(&mut fs::File::open(&exe)?, &mut hash)?;
        let binding = prepare(&host, &format!("{:x}", hash.finalize()))?;
        fs::write(
            bin.join("chaldea-runtime.sha256"),
            format!("{} {}\n", binding.version, binding.runtime_sha256),
        )?;
        fs::write(
            binding_path(&bin, &binding.config.worktree)?,
            encode(&binding)?,
        )?;
        Ok((exe, binding))
    }

    fn runtime(&self, exe: &Path) -> Command {
        let mut cmd = Command::new(exe);
        cmd.current_dir(self.root.path())
            .env_remove("CHALDEA_MANAGED_TURN")
            .env("ORCA_CLI_COMMAND", self.root.path().join("no-orca"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CONFIG_GLOBAL",
                self.root.path().join("no-global-config"),
            );
        cmd
    }

    fn cli(&self, command: &str) -> Command {
        let mut cmd = self.runtime(Path::new(env!("CARGO_BIN_EXE_chaldea-runtime")));
        cmd.args(["--state-dir", self.state, command]);
        cmd
    }

    fn handoff(&self, exe: &Path, tree: &Path) -> Command {
        let mut cmd = self.runtime(exe);
        cmd.args(["handoff", "--worktree"]).arg(tree);
        cmd
    }

    fn workflow(&self) -> Command {
        self.workflow_at(Path::new(env!("CARGO_BIN_EXE_chaldea-runtime")))
    }

    fn workflow_at(&self, exe: &Path) -> Command {
        let mut cmd = self.runtime(exe);
        cmd.args([
            "--state-dir",
            self.state,
            "workflow",
            "--worktree",
            "repo",
            "--agents-md",
            "repo/AGENTS.md",
            "--plan",
            "plan.json",
        ]);
        cmd
    }

    fn store(&self) -> Result<StateStore> {
        StateStore::open(
            &self.root.path().join(self.state),
            &[],
            DEFAULT_DB_FILENAME,
            false,
        )
    }

    // Park an admitted workflow at its first adapter decision, without a paid turn.
    fn interrupted(&self) -> Result<RunRecord> {
        self.interrupt(self.workflow())
    }

    fn interrupt(&self, mut cmd: Command) -> Result<RunRecord> {
        let mut manager = cmd.arg("--foreground").stdout(Stdio::piped()).spawn()?;
        let mut line = String::new();
        use std::io::{BufRead, BufReader};
        BufReader::new(manager.stdout.take().unwrap()).read_line(&mut line)?;
        let receipt: Value = serde_json::from_str(&line)?;
        let id = receipt["run_id"].as_str().context("Missing receipt")?;
        let held = self.until_decision(id)?;
        manager.kill()?;
        manager.wait()?;
        let store = self.store()?;
        store.resolve_decision(
            id,
            1,
            held["open_decisions"][0]["decision_id"].as_i64().unwrap(),
            true,
            "",
        )?;
        store.get_run(id)
    }

    fn until(&self, id: &str, ready: impl Fn(&StateStore) -> Result<bool>) -> Result<Value> {
        let deadline = Instant::now() + Duration::from_secs(30);
        let store = self.store()?;
        loop {
            let observed = ready(&store)?;
            let expired = Instant::now() >= deadline;
            if observed || expired {
                // CLI status copies the database and WAL for isolation; only do it once.
                let snap = success(self.cli("status").args([
                    "--run-id",
                    id,
                    "--json",
                    "--no-orca-probe",
                ]))?;
                ensure!(!expired, "Manager did not settle: {snap}");
                return Ok(snap);
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    fn until_released(&self, id: &str) -> Result<Value> {
        let snap = self.until(id, |store| Ok(!store.manager_present(id)?))?;
        ensure!(snap["manager_present"] == false, "{snap}");
        Ok(snap)
    }

    fn until_decision(&self, id: &str) -> Result<Value> {
        let snap = self.until(id, |store| Ok(!store.list_decisions(id, true)?.is_empty()))?;
        ensure!(snap["open_decisions"][0].is_object(), "{snap}");
        Ok(snap)
    }

    fn until_waiting(&self, id: &str, epoch: i64) -> Result<Value> {
        let snap = self.until(id, |store| {
            Ok(store.get_run(id)?.owner_epoch == epoch && store.manager_present(id)?)
        })?;
        ensure!(snap["manager_present"] == true, "{snap}");
        ensure!(snap["owner_epoch"] == epoch, "{snap}");
        ensure!(snap["waiting_reason"] == "waiting_event", "{snap}");
        Ok(snap)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // Assertion failures must also retire any manager created in this private store.
        let Ok(store) = self.store() else { return };
        for run in store.list_runs().unwrap_or_default() {
            if run.status == RunStatus::Active {
                let _ = store.cancel_run(&run.run_id);
            }
            if store.manager_present(&run.run_id).unwrap_or(false) {
                let _ = self.until_released(&run.run_id);
            }
        }
    }
}

#[test]
fn handoff_discovers_without_git_or_state_and_refuses_drift() -> Result<()> {
    let mut f = Fixture::new(POLICY)?;
    let (exe, mut binding) = f.install_handoff()?;
    let tree = &binding.config.worktree;
    let discover = || f.handoff(&exe, tree);
    let view = success(discover().env("PATH", ""))?;
    assert_eq!(view, serde_json::to_value(&binding)?);
    assert_eq!(
        discover().arg("--resume-only").output()?.status.code(),
        Some(2)
    );
    refused(
        f.runtime(&exe)
            .args(["--state-dir", "other", "handoff", "--worktree"])
            .arg(tree),
    )?;
    refused(discover().env("CHALDEA_MANAGED_TURN", "1"))?;
    refused(&mut f.handoff(&exe, Path::new("repo")))?;
    refused(&mut f.handoff(&exe, f.root.path()))?;
    let traversal = discover().args(["--key", "../issue-42"]).output()?;
    assert!(!traversal.status.success());
    assert!(String::from_utf8_lossy(&traversal.stderr).contains("invalid workflow key"));

    let policy = binding.host.join("AGENTS.md");
    fs::write(&policy, format!("{POLICY}\n"))?;
    refused(&mut discover())?;
    fs::write(policy, POLICY)?;
    let config = binding.host.join("workflow.json");
    let mut changed = binding.config.clone();
    changed.budget_turns += 1;
    fs::write(&config, serde_json::to_vec(&changed)?)?;
    refused(&mut discover())?;
    fs::write(config, serde_json::to_vec(&binding.config)?)?;

    // Matching receipts must not substitute for hashing the actual installed executable.
    let bin = exe.parent().unwrap();
    binding.runtime_sha256 = "0".repeat(64);
    fs::write(
        bin.join("chaldea-runtime.sha256"),
        format!("{} {}\n", binding.version, binding.runtime_sha256),
    )?;
    fs::write(binding_path(bin, tree)?, encode(&binding)?)?;
    refused(&mut discover())?;
    assert!(fs::read_dir(binding.host.join("state"))?.next().is_none());
    Ok(())
}

#[test]
fn handoff_rejects_private_roots_in_the_linked_checkouts_common_repository() -> Result<()> {
    let mut f = Fixture::new(POLICY)?;
    let (exe, binding) = f.install_handoff()?;
    let primary = &binding.config.worktree;
    let out = git_command()
        .current_dir(primary)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", f.root.path().join("no-global-config"))
        .args(["worktree", "add", "--detach", "../linked", "HEAD"])
        .output()?;
    ensure!(out.status.success(), "git worktree add: {out:?}");
    let mut config = binding.config.clone();
    config.worktree = primary.with_file_name("linked");
    config.settings_global = Some(primary.clone());
    fs::write(
        binding.host.join("workflow.json"),
        serde_json::to_vec(&config)?,
    )?;
    let linked = prepare(&binding.host, &binding.runtime_sha256)?;
    fs::write(
        binding_path(exe.parent().unwrap(), &config.worktree)?,
        encode(&linked)?,
    )?;
    refused(&mut f.handoff(&exe, &config.worktree))?;
    refused(
        f.handoff(&exe, &config.worktree)
            .args(["--key", "issue-42"]),
    )?;
    assert!(fs::read_dir(binding.host.join("state"))?.next().is_none());
    Ok(())
}

#[test]
fn direct_workflow_cannot_replace_a_registration_or_adopt_its_run() -> Result<()> {
    let mut f = Fixture::new(POLICY)?;
    let (exe, binding) = f.install_handoff()?;
    let tree = &binding.config.worktree;
    let receipt = binding_path(exe.parent().unwrap(), tree)?;
    let direct = || {
        let mut cmd = f.runtime(&exe);
        cmd.args(["--state-dir", f.state, "workflow", "--worktree"])
            .arg(tree)
            .arg("--agents-md")
            .arg(binding.host.join("AGENTS.md"))
            .arg("--plan")
            .arg(binding.host.join("plans/issue-42.json"))
            .arg("--settings-global")
            .arg(binding.config.settings_global.as_ref().unwrap())
            .arg("--settings-host")
            .arg(binding.config.settings_host.as_ref().unwrap());
        cmd
    };
    refused(&mut direct())?;
    fs::write(&receipt, b"invalid")?;
    refused(&mut direct())?;
    assert!(fs::read_dir(binding.host.join("state"))?.next().is_none());

    fs::write(&receipt, encode(&binding)?)?;
    let run = success(f.handoff(&exe, tree).args(["--key", "issue-42"]))?;
    let id = run["run_id"].as_str().context("Missing run ID")?;
    fs::remove_file(receipt)?;
    refused(direct().arg("--resume-only"))?;
    success(f.cli("cancel").args(["--run-id", id]))?;
    f.until_released(id)?;
    Ok(())
}

#[test]
fn side_by_side_engines_cannot_bypass_or_replace_the_registered_manager() -> Result<()> {
    let mut f = Fixture::new(POLICY)?;
    let (exe, binding) = f.install_handoff()?;
    let tree = &binding.config.worktree;
    let bin = exe.parent().unwrap();
    let home = bin.parent().unwrap();
    let versioned = home.join("engines").join(&binding.version);
    let other = versioned.join(exe.file_name().unwrap());
    fs::create_dir_all(&versioned)?;
    fs::write(home.join("engines/1.2.3"), b"unrelated")?;
    fs::copy(&exe, &other)?;
    fs::copy(
        bin.join("chaldea-runtime.sha256"),
        versioned.join("chaldea-runtime.sha256"),
    )?;
    let original = binding_path(bin, tree)?;
    let duplicate = binding_path(&versioned, tree)?;
    assert_eq!(registered_engine(home, tree)?.as_deref(), Some(bin));
    assert!(ensure_engine_scope(&versioned, tree).is_err());
    refused(&mut f.workflow_at(&other))?;
    refused(&mut f.handoff(&other, tree))?;
    refused(f.handoff(&other, tree).args(["--key", "issue-42"]))?;

    // The legacy bin must also honor a sole versioned registration.
    fs::rename(&original, &duplicate)?;
    assert_eq!(registered_engine(home, tree)?.as_ref(), Some(&versioned));
    assert_eq!(
        success(&mut f.handoff(&other, tree))?,
        serde_json::to_value(&binding)?
    );
    assert!(ensure_engine_scope(bin, tree).is_err());
    refused(&mut f.workflow_at(&exe))?;
    let saved = home.join("saved-receipt");
    fs::rename(&duplicate, &saved)?;
    // An empty registration set is not direct-launch or recovery authority.
    for engine in [&exe, &other] {
        refused(&mut f.workflow_at(engine))?;
        refused(f.workflow_at(engine).arg("--resume-only"))?;
    }

    // A matching receipt from an older release holds the worktree without
    // requiring that release's executable to be readable by this one.
    let mut previous = binding.clone();
    previous.version = "0.1.0".into();
    let older = home.join("engines").join(&previous.version);
    fs::create_dir(&older)?;
    let old_path = binding_path(&older, tree)?;
    fs::write(&old_path, encode(&previous)?)?;
    assert_eq!(registered_engine(home, tree)?, Some(older));
    refused(&mut f.workflow_at(&other))?;
    fs::remove_file(old_path)?;
    fs::rename(saved, &original)?;
    assert!(fs::read_dir(binding.host.join("state"))?.next().is_none());

    let started = success(f.handoff(&exe, tree).args(["--key", "issue-42"]))?;
    let id = started["run_id"].as_str().context("Missing run ID")?;
    let store = f.store()?;
    let before = store.get_run(id)?;
    let limits = store.limit_status(id)?;
    fs::copy(&original, &duplicate)?;
    assert!(registered_engine(home, tree).is_err());
    for engine in [&exe, &other] {
        refused(&mut f.handoff(engine, tree))?;
        refused(f.handoff(engine, tree).args(["--key", "issue-42"]))?;
    }
    fs::remove_file(duplicate)?;
    let attached = success(
        f.handoff(&exe, tree)
            .args(["--key", "issue-42", "--resume-only"]),
    )?;
    assert_eq!(attached["action"], "attached");
    assert_eq!(attached["owner_id"], started["owner_id"]);
    let after = store.get_run(id)?;
    assert_eq!(after.owner_epoch, before.owner_epoch);
    assert_eq!(after.budget_max_turns, before.budget_max_turns);
    assert_eq!(after.budget_max_usd, before.budget_max_usd);
    assert_eq!(
        store.limit_status(id)?["deadline_at"],
        limits["deadline_at"]
    );
    success(f.cli("cancel").args(["--run-id", id]))?;
    f.until_released(id)?;
    Ok(())
}

#[test]
fn engine_discovery_fails_closed_on_damaged_registrations_and_install_locks() -> Result<()> {
    let mut f = Fixture::new(POLICY)?;
    let (exe, binding) = f.install_handoff()?;
    let tree = &binding.config.worktree;
    let bin = exe.parent().unwrap();
    let home = bin.parent().unwrap();
    let engines = home.join("engines");
    let old = engines.join("0.1.0");
    fs::create_dir_all(&old)?;
    let lock = home.join(".chaldea-install.lock");
    fs::create_dir(&lock)?;
    refused(&mut f.handoff(&exe, tree))?;
    refused(f.handoff(&exe, tree).args(["--key", "issue-42"]))?;
    fs::remove_dir(lock)?;
    let broken = binding_path(&old, tree)?;
    fs::write(&broken, b"damaged")?;
    assert!(registered_engine(home, tree).is_err());
    refused(&mut f.handoff(&exe, tree))?;
    fs::remove_file(binding_path(bin, tree)?)?;
    refused(&mut f.workflow_at(&exe))?;
    fs::rename(&old, engines.join("custom"))?;
    assert!(registered_engine(home, tree)?.is_none());
    for name in [".caldea-install.lock", ".chaldea-install.lock"] {
        let lock = home.join(name);
        fs::create_dir(&lock)?;
        refused(&mut f.workflow_at(&exe))?;
        fs::remove_dir(lock)?;
    }
    #[cfg(unix)]
    {
        fs::remove_file(binding_path(&engines.join("custom"), tree)?)?;
        std::os::unix::fs::symlink(engines.join("custom"), &old)?;
        assert!(registered_engine(home, tree).is_err());
        refused(&mut f.workflow_at(&exe))?;
    }
    assert!(fs::read_dir(binding.host.join("state"))?.next().is_none());
    Ok(())
}

#[test]
fn handoff_admits_only_the_bound_plan_and_rejoins_one_offline_manager() -> Result<()> {
    // A checkout policy cannot substitute for the private approval.
    let mut f = Fixture::new(&POLICY.replace("approval: auto", "approval: ask"))?;
    let (exe, binding) = f.install_handoff()?;
    let plan = binding.host.join("plans/issue-42.json");
    let request = || {
        let mut cmd = f.handoff(&exe, &binding.config.worktree);
        cmd.args(["--key", "issue-42"]);
        cmd
    };
    refused(request().env("CHALDEA_MANAGED_TURN", "1"))?;
    refused(request().arg("--resume-only"))?;
    for (field, value) in [("key", json!("another")), ("budget_retries", json!(1))] {
        let mut changed = f.approved.clone();
        changed[field] = value;
        fs::write(&plan, serde_json::to_vec(&changed)?)?;
        refused(request().arg("--foreground"))?;
    }
    fs::write(&plan, serde_json::to_vec(&f.approved)?)?;
    let alias = binding.config.worktree.join(".git/shared-plan.json");
    fs::hard_link(&plan, &alias)?;
    refused(&mut request())?;
    fs::remove_file(alias)?;
    assert!(fs::read_dir(binding.host.join("state"))?.next().is_none());
    let started = success(&mut request())?;
    assert_eq!(started["action"], "started");
    let id = started["run_id"].as_str().context("Missing run ID")?;
    let held = f.until_decision(id)?;
    assert_eq!(held["turns_used"], 0);
    assert_eq!(
        held["open_decisions"][0]["requested_permission"],
        "supported_unattended_adapter"
    );
    let attached = success(request().args(["--resume-only", "--foreground"]))?;
    assert_eq!(attached["action"], "attached");
    assert_eq!(attached["owner_id"], started["owner_id"]);
    success(f.cli("cancel").args(["--run-id", id]))?;
    f.until_released(id)?;
    let stopped = success(request().arg("--resume-only"))?;
    assert_eq!(stopped["action"], "stopped");
    assert_eq!(stopped["status"], "cancelled");
    assert_eq!(stopped["run_id"], id);
    assert!(f.store()?.list_attempts(id)?.is_empty());
    Ok(())
}

#[test]
fn workflow_refuses_unapproved_inputs_before_creating_state() -> Result<()> {
    let ask = Fixture::new(&POLICY.replace("approval: auto", "approval: ask"))?;
    refused(&mut ask.workflow())?;
    assert!(!ask.root.path().join("state").exists());
    drop(ask);

    let f = Fixture::new(POLICY)?;
    refused(f.workflow().arg("--resume-only"))?;
    refused(f.workflow().env("CHALDEA_MANAGED_TURN", "1"))?;
    let plan = f.root.path().join("plan.json");
    for (field, value) in [
        ("head", json!("a".repeat(40))),
        ("kind", json!("review")),
        ("budget_turns", json!(0)),
        ("budget_usd", json!(0.0)),
    ] {
        let mut changed = f.approved.clone();
        changed[field] = value;
        fs::write(&plan, changed.to_string())?;
        refused(&mut f.workflow())?;
    }
    fs::write(&plan, f.approved.to_string())?;
    fs::rename(plan, f.root.path().join("repo/plan.json"))?;
    refused(&mut f.workflow())?;
    refused(f.cli("workflow").args([
        "--worktree",
        "repo",
        "--agents-md",
        "repo/AGENTS.md",
        "--plan",
        "repo/plan.json",
    ]))?;
    assert!(!f.root.path().join("state").exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn unregistered_workflow_accepts_a_unix_checkout_named_aux() -> Result<()> {
    let f = Fixture::new(POLICY)?;
    fs::rename(f.root.path().join("repo"), f.root.path().join("aux"))?;
    let direct = || {
        let mut cmd = f.cli("workflow");
        cmd.args([
            "--worktree",
            "aux",
            "--agents-md",
            "aux/AGENTS.md",
            "--plan",
            "plan.json",
        ]);
        cmd
    };
    let run = success(&mut direct())?;
    assert_eq!(run["action"], "started");
    let id = run["run_id"].as_str().context("Missing run ID")?;
    let attached = success(direct().arg("--resume-only"))?;
    assert_eq!(attached["action"], "attached");
    assert_eq!(attached["run_id"], id);
    success(f.cli("cancel").args(["--run-id", id]))?;
    f.until_released(id)?;
    let stopped = success(direct().arg("--resume-only"))?;
    assert_eq!(stopped["action"], "stopped");
    assert_eq!(stopped["run_id"], id);
    Ok(())
}

#[test]
fn separate_direct_engine_ignores_unrelated_sibling_names() -> Result<()> {
    let f = Fixture::new(POLICY)?;
    // Pin the real temp root so macOS's /var alias is not the link under test.
    let root = f.root.path().canonicalize()?;
    fs::create_dir(root.join("bin"))?;
    let engines = root.join("engines");
    fs::create_dir(&engines)?;
    let file = engines.join("1.2.3");
    fs::write(&file, b"unrelated")?;
    fs::write(root.join("packages"), b"unrelated")?;
    #[cfg(unix)]
    {
        let link = engines.join("2.3.4");
        std::os::unix::fs::symlink(&file, &link)?;
        assert!(registered_engine(&root, &root.join("repo")).is_err());
        fs::remove_file(link)?;
    }
    assert_eq!(registered_engine(&root, &root.join("repo"))?, None);
    let exe = root
        .join("bin")
        .join(format!("chaldea-runtime{}", env::consts::EXE_SUFFIX));
    fs::copy(env!("CARGO_BIN_EXE_chaldea-runtime"), &exe)?;
    let run = success(&mut f.workflow_at(&exe))?;
    let id = run["run_id"].as_str().context("Missing run ID")?;
    assert_eq!(
        success(f.workflow_at(&exe).arg("--resume-only"))?["run_id"],
        id
    );
    success(f.cli("cancel").args(["--run-id", id]))?;
    f.until_released(id)?;
    assert_eq!(fs::read(file)?, b"unrelated");
    Ok(())
}

#[test]
fn detached_workflow_attaches_resumes_and_cancels_without_spending() -> Result<()> {
    let f = Fixture::new(POLICY)?;
    let mut first = f.workflow();
    let other = thread::spawn(move || success(&mut first));
    let mut started = success(&mut f.workflow())?;
    let mut attached = other.join().unwrap()?;
    if attached["action"] == "started" {
        std::mem::swap(&mut started, &mut attached);
    }
    assert_eq!(started["action"], "started");
    assert_eq!(attached["action"], "attached");
    assert_eq!(attached["report"], started["report"]);
    assert_eq!(attached["owner_id"], started["owner_id"]);
    assert_eq!(started["status"], "active");
    let id = started["run_id"].as_str().context("Missing run ID")?;
    let held = f.until_decision(id)?;
    assert_eq!(held["manager_present"], true);
    assert_eq!(held["tasks"][0]["status"], "blockedDecision");
    assert_eq!(held["open_decisions"][0]["task_id"], 1);
    assert_eq!(held["owner_epoch"], started["owner_epoch"]);
    assert_eq!(held["tasks"][1]["task_id"], 2);
    assert_eq!(held["tasks"][1]["status"], "ready");
    assert_eq!(
        held["open_decisions"][0]["requested_permission"],
        "supported_unattended_adapter"
    );
    assert_eq!(held["turns_used"], 0);
    for receipt in [
        success(&mut f.workflow())?,
        success(f.workflow().arg("--resume-only"))?,
    ] {
        assert_eq!(
            receipt["action"],
            "attached",
            "First manager report: {:?}",
            fs::read_to_string(started["report"].as_str().unwrap())
        );
        assert_eq!(receipt["run_id"], id);
        assert_eq!(receipt["owner_epoch"], held["owner_epoch"]);
        assert_eq!(receipt["owner_id"], held["owner_id"]);
    }

    let plan = f.root.path().join("plan.json");
    let mut changed = f.approved.clone();
    changed["key"] = json!("different-assignment");
    fs::write(&plan, changed.to_string())?;
    refused(&mut f.workflow())?;
    changed = f.approved.clone();
    changed["tasks"][0]["spec"] = json!("Expand scope");
    fs::write(&plan, changed.to_string())?;
    refused(&mut f.workflow())?;
    changed = f.approved.clone();
    changed["budget_turns"] = json!(100);
    fs::write(&plan, changed.to_string())?;
    refused(f.workflow().arg("--resume-only"))?;
    fs::write(&plan, f.approved.to_string())?;

    // Rejecting the only runnable task lets watch exit without cancelling the run.
    let decision = held["open_decisions"][0]["decision_id"].to_string();
    let rejected = success(f.cli("decide").args([
        "--run-id",
        id,
        "--task-id",
        "1",
        "--decision-id",
        &decision,
        "--reject",
    ]))?;
    assert_eq!(rejected["status"], "rejected");
    let idle = f.until_released(id)?;
    assert_eq!(idle["tasks"][0]["status"], "rejected");
    assert_eq!(idle["recovery"]["route"], "stopped");
    assert_eq!(idle["owner_epoch"], held["owner_epoch"]);
    assert_eq!(idle["turns_used"], 0);
    refused(f.cli("resume").args([
        "--run-id",
        id,
        "--agents-md",
        "repo/AGENTS.md",
        "--max-steps",
        "0",
    ]))?;

    // Keep the resumed manager observable until explicit cancellation, not a timed sleep.
    success(f.cli("wait-for").args([
        "--run-id",
        id,
        "--task-id",
        "2",
        "--kind",
        "test",
        "--event-id",
        "offline-check",
    ]))?;
    let resumed = success(f.workflow().arg("--resume-only"))?;
    assert_eq!(resumed["action"], "resumed");
    assert_eq!(resumed["run_id"], id);
    assert_eq!(
        resumed["owner_epoch"],
        held["owner_epoch"].as_i64().unwrap() + 1
    );
    let waiting = f.until_waiting(id, resumed["owner_epoch"].as_i64().unwrap())?;
    assert_eq!(
        waiting["limits"]["deadline_at"],
        held["limits"]["deadline_at"]
    );
    assert_eq!(waiting["budget_max_turns"], 6);
    assert_eq!(waiting["turns_used"], 0);

    let cancelled = success(f.cli("cancel").args(["--run-id", id]))?;
    assert_eq!(cancelled["status"], "cancelled");
    let end = f.until_released(id)?;
    assert_eq!(end["status"], "cancelled");
    assert_eq!(end["turns_used"], 0);
    assert_eq!(end["cost_usd"], 0.0);
    let stopped = success(f.workflow().arg("--resume-only"))?;
    assert_eq!(stopped["action"], "stopped");
    assert_eq!(stopped["status"], "cancelled");
    assert_eq!(stopped["owner_epoch"], end["owner_epoch"]);
    let store = f.store()?;
    assert_eq!(store.list_runs()?.len(), 1);
    assert!(store.list_attempts(id)?.is_empty());
    assert!(store.list_outbox(id)?.is_empty());
    assert!(!store.manager_present(id)?);
    Ok(())
}

#[test]
fn workflow_requires_clean_initial_checkout() -> Result<()> {
    let f = Fixture::new(POLICY)?;
    fs::write(f.root.path().join("repo/calc.rs"), "unapproved edits")?;
    refused(&mut f.workflow())?;
    assert!(f.store()?.list_runs()?.is_empty());
    Ok(())
}

#[test]
fn recovery_refuses_edits_before_the_first_worker_and_replaced_git_roots() -> Result<()> {
    let f = Fixture::new(POLICY)?;
    let run = f.interrupted()?;
    let repo = f.root.path().join("repo");
    let calc = repo.join("calc.rs");
    let original = fs::read(&calc)?;
    fs::write(&calc, "unexpected edit")?;
    refused(f.workflow().arg("--resume-only"))?;
    fs::write(&calc, original)?;
    let moved = f.root.path().join("moved");
    fs::rename(&repo, &moved)?;
    let out = git_command()
        .current_dir(&moved)
        .args(["worktree", "add", "--detach"])
        .arg(&repo)
        .arg("HEAD")
        .output()?;
    ensure!(out.status.success(), "{out:?}");
    assert_eq!(
        chaldea_runtime::disk_gate::snapshot_worktree(&repo)?.rev_id,
        run.base_rev
    );
    refused(&mut f.workflow())?;
    let store = f.store()?;
    assert_eq!(store.get_run(&run.run_id)?.owner_epoch, run.owner_epoch);
    assert!(store.list_attempts(&run.run_id)?.is_empty());
    Ok(())
}

#[test]
fn long_event_rest_survives_manager_loss_without_extending_deadline() -> Result<()> {
    use chrono::{DateTime, TimeDelta, Utc};
    for hours in [24, 48] {
        let mut f = Fixture::new(POLICY)?;
        f.approved["deadline"] = json!(format!("{hours}h"));
        f.approved["budget_active"] = json!("1m");
        let plan = f.root.path().join("plan.json");
        fs::write(&plan, f.approved.to_string())?;
        let run = f.interrupted()?;
        let id = &run.run_id;
        let store = f.store()?;
        let window = TimeDelta::hours(hours);
        let initial = store.limit_status(id)?;
        let deadline = initial["deadline_at"]
            .as_str()
            .unwrap()
            .parse::<DateTime<Utc>>()?;
        assert_eq!(deadline - run.created_at.parse::<DateTime<Utc>>()?, window);
        success(f.cli("wait-for").args([
            "--run-id",
            id,
            "--task-id",
            "1",
            "--kind",
            "ci",
            "--event-id",
            "build-7",
        ]))?;

        // Move the private ledger, never the system clock, while no manager exists.
        let age = |remaining: i64| -> Result<String> {
            ensure!(!store.manager_present(id)?);
            let end = Utc::now() + TimeDelta::minutes(remaining);
            let at = end.to_rfc3339();
            let mut db = rusqlite::Connection::open(&store.db_path)?;
            let tx = db.transaction()?;
            tx.execute(
                "UPDATE runs SET created_at=? WHERE run_id=?",
                ((end - window).to_rfc3339(), id),
            )?;
            tx.execute(
                "UPDATE run_limits SET deadline_at=? WHERE run_id=?",
                (&at, id),
            )?;
            tx.commit()?;
            Ok(at)
        };
        let original = age(5)?;
        let mut epoch = run.owner_epoch;
        for _ in 0..2 {
            let mut manager = f
                .workflow()
                .args(["--resume-only", "--foreground"])
                .stdout(Stdio::null())
                .spawn()?;
            let observed = f.until_waiting(id, epoch + 1);
            manager.kill()?;
            manager.wait()?;
            let resting = observed?;
            epoch += 1;
            assert_eq!(resting["limits"]["deadline_at"], original);
            assert_eq!(resting["limits"]["active_secs_used"], 0);
            assert_eq!(resting["limits"]["tokens_used"], 0);
            assert_eq!(resting["turns_used"], 0);
        }
        age(-1)?;
        assert!(!store.signal_event(id, 1, "build-7")?);
        let expired = success(f.workflow().arg("--resume-only"))?;
        assert_eq!(expired["action"], "stopped");
        assert_eq!(expired["owner_epoch"], epoch);
        assert_eq!(store.limit_status(id)?["stop_reason"], "deadline_expired");
        assert!(store.list_attempts(id)?.is_empty() && store.list_outbox(id)?.is_empty());
    }
    Ok(())
}

fn report_worker(store: &StateStore, run: &RunRecord, action: i64) -> Result<()> {
    let id = &run.run_id;
    let epoch = run.owner_epoch;
    let (_, attempt) = store.dispatch_action(
        id, epoch, action, "worker", "offline", "model", "medium", None,
    )?;
    store.reconcile_action(id, epoch, action, Some(true), 0.0)?;
    store.receive_delivery_and_schedule(
        id,
        epoch,
        50,
        1,
        DeliveryOutcome::WorkerExited,
        DeliveryOptions {
            rev: Some(&run.base_rev),
            attempt_id: Some(attempt.attempt_id),
            reported: true,
            exit_code: Some(0),
            ..Default::default()
        },
    )?;
    Ok(())
}

#[test]
fn reconciled_helper_blocks_managed_review_across_restart_without_spending() -> Result<()> {
    let f = Fixture::new(POLICY)?;
    let run = f.interrupted()?;
    let store = f.store()?;
    let id = &run.run_id;
    let epoch = run.owner_epoch;
    let worker = store
        .schedule_action(id, epoch, 1, ActionKind::WorkerTurn, None, None)?
        .context("worker")?;
    report_worker(&store, &run, worker.action_id)?;
    register_session(
        &store,
        RegisterSession {
            run_id: id.clone(),
            task_id: 0,
            role: SessionRole::Helper,
            surface: SessionSurface::OrcaWorker,
            handle: "helper-1".into(),
            pid: None,
            pid_start_marker: None,
            keep_reason: None,
        },
    )?;
    assert_eq!(mark_reconciled(&store, id, 0, "helper-1")?, 1);
    let mut supervisor = chaldea_runtime::supervisor::UnattendedSupervisor::new(
        &store,
        Default::default(),
        Default::default(),
        Duration::ZERO,
    );
    supervisor.step_once(id, epoch)?;
    let verified = store.get_task(id, 1)?;
    assert_eq!(verified.status, TaskStatus::Verified);
    assert_eq!(verified.review_round, 0);
    assert_eq!(store.get_run(id)?.turns_used, 1);
    let next = supervisor.resume_and_reconcile(id, "recovery")?;
    let hold = supervisor.step_once(id, next.epoch)?;
    assert!(!hold.progressed && hold.notes.iter().any(|n| n.contains("sessions")));
    assert!(store
        .schedule_action(id, next.epoch, 1, ActionKind::ReviewerTurn, None, None)?
        .is_none());
    assert_eq!(store.get_task(id, 1)?, verified);
    assert_eq!(store.list_outbox(id)?.len(), 1);
    assert_eq!(store.list_attempts(id)?.len(), 1);
    assert!(store.list_decisions(id, true)?.is_empty());
    Ok(())
}

#[test]
fn archive_only_a_cancelled_exited_bound_worker() -> Result<()> {
    let mut f = Fixture::new(POLICY)?;
    let (exe, binding) = f.install_handoff()?;
    let tree = &binding.config.worktree;
    let bin = exe.parent().unwrap();
    let mut request = f.handoff(&exe, tree);
    request.args(["--key", "issue-42"]);
    let run = f.interrupt(request)?;
    let store = f.store()?;
    let id = &run.run_id;
    let ep = run.owner_epoch;
    let action = store
        .schedule_action(id, ep, 1, ActionKind::WorkerTurn, None, None)?
        .unwrap();
    let (_, a) = store.dispatch_action(
        id,
        ep,
        action.action_id,
        "worker",
        "offline",
        "model",
        "medium",
        None,
    )?;
    store.reconcile_action(id, ep, action.action_id, None, 0.0)?;
    let archive = || {
        let mut c = f.runtime(Path::new(env!("CARGO_BIN_EXE_chaldea-runtime")));
        c.arg("archive-cancelled")
            .arg("--runtime-dir")
            .arg(bin)
            .arg("--worktree")
            .arg(tree)
            .args(["--key", "issue-42", "--accept-unknown-for", id]);
        c
    };
    refused(&mut archive())?;
    let mut child = git_command()
        .args(["hash-object", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .current_dir(tree)
        .spawn()?;
    let marker = get_process_start_marker(child.id()).context("Missing process marker")?;
    store.record_attempt_process(id, ep, a.attempt_id, Some(child.id()), Some(&marker), None)?;
    let cancelled = store.cancel_run(id)?;
    refused(&mut archive())?;
    assert!(child.wait()?.success());
    let db = rusqlite::Connection::open(&store.db_path)?;
    db.execute(
        "UPDATE attempts SET pid=NULL,pid_start_time=NULL WHERE run_id=?",
        [id],
    )?;
    refused(&mut archive())?;
    db.execute("UPDATE attempts SET pid=? WHERE run_id=?", (child.id(), id))?;
    refused(&mut archive())?;
    db.execute(
        "UPDATE attempts SET pid_start_time=? WHERE run_id=?",
        (&marker, id),
    )?;
    assert!(git_command()
        .current_dir(tree)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.org",
            "commit",
            "--allow-empty",
            "-m",
            "later"
        ])
        .status()?
        .success());
    fs::write(tree.join("later.txt"), "independent change")?;
    refused(
        f.handoff(&exe, tree)
            .args(["--key", "issue-42", "--resume-only", "--foreground"]),
    )?;
    let plan = binding.host.join("plans/issue-42.json");
    let original = fs::read(&plan)?;
    fs::write(&plan, [original.as_slice(), b"\n"].concat())?;
    refused(&mut archive())?;
    fs::write(&plan, original)?;
    fs::write(binding.host.join("AGENTS.md"), format!("{POLICY}\n"))?;
    refused(&mut archive())?;
    fs::write(binding.host.join("AGENTS.md"), POLICY)?;
    let receipt = bin.join("chaldea-runtime.sha256");
    let original = fs::read(&receipt)?;
    fs::write(&receipt, "wrong")?;
    refused(&mut archive())?;
    fs::write(&receipt, original)?;
    for name in [".caldea-install.lock", ".chaldea-install.lock"] {
        let busy = bin.join(name);
        fs::create_dir(&busy)?;
        refused(&mut archive())?;
        fs::remove_dir(busy)?;
        assert!(!bin.join(".caldea-install.lock").exists());
    }
    let lock = store.manager_lock(id)?;
    refused(&mut archive())?;
    drop(lock);
    assert_eq!(store.get_run(id)?, cancelled);
    let held = store.list_outbox(id)?;
    let backup = f.root.path().canonicalize()?.join("original");
    fs::create_dir(&backup)?;
    let registration = binding_path(bin, tree)?;
    for path in [&exe, &registration, &receipt] {
        fs::copy(path, backup.join(path.file_name().unwrap()))?;
    }
    let mut replacement = binding.clone();
    replacement.version = "1.0.0".into();
    fs::write(&registration, encode(&replacement)?)?;
    fs::write(&receipt, format!("1.0.0 {}\n", replacement.runtime_sha256))?;
    refused(&mut archive())?;
    let historical = || {
        let mut c = archive();
        c.arg("--original-runtime-dir").arg(&backup);
        c
    };
    let original_receipt = backup.join("chaldea-runtime.sha256");
    let saved = fs::read(&original_receipt)?;
    fs::write(&original_receipt, "invalid")?;
    refused(&mut historical())?;
    fs::write(&original_receipt, saved)?;
    assert_eq!(store.get_run(id)?, cancelled);
    let result = success(&mut historical())?;
    assert_eq!(result["effects"], "unknown");
    assert!(result["outside_scope_unattributed"]
        .as_array()
        .unwrap()
        .contains(&json!("later.txt")));
    let archived = store.get_run(id)?;
    assert_eq!(archived.status, RunStatus::Cancelled);
    assert_eq!(archived.active_writer_attempt_id, None);
    assert_eq!(archived.turns_used, cancelled.turns_used);
    assert_eq!(archived.cost_usd, cancelled.cost_usd);
    assert_eq!(
        store.list_attempts(id)?[0].outcome.as_deref(),
        Some("exited_no_report")
    );
    assert_eq!(store.list_outbox(id)?, held);
    assert_eq!(success(&mut historical())?, result);
    assert_eq!(store.get_run(id)?, archived);
    Ok(())
}

#[test]
fn stopped_workflows_reconcile_exits_but_never_redispatch() -> Result<()> {
    for (kind, role) in [
        (ActionKind::WorkerTurn, "worker"),
        (ActionKind::ReviewerTurn, "reviewer"),
    ] {
        let f = Fixture::new(POLICY)?;
        let run = f.interrupted()?;
        let store = f.store()?;
        let id = &run.run_id;
        let epoch = run.owner_epoch;
        let worker = store
            .schedule_action(id, epoch, 1, ActionKind::WorkerTurn, None, None)?
            .unwrap();
        let action = if kind == ActionKind::ReviewerTurn {
            report_worker(&store, &run, worker.action_id)?;
            chaldea_runtime::supervisor::UnattendedSupervisor::new(
                &store,
                Default::default(),
                Default::default(),
                Duration::ZERO,
            )
            .step_once(id, epoch)?;
            store
                .list_outbox(id)?
                .into_iter()
                .find(|a| a.kind == kind)
                .context("Verification did not schedule review")?
        } else {
            worker
        };
        let (_, attempt) = store.dispatch_action(
            id,
            epoch,
            action.action_id,
            role,
            "offline",
            "model",
            "medium",
            None,
        )?;
        let mut child = git_command()
            .args(["hash-object", "--stdin"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .current_dir(&run.worktree_path)
            .spawn()?;
        let marker =
            get_process_start_marker(child.id()).context("Missing process start marker")?;
        store.record_attempt_process(
            id,
            epoch,
            attempt.attempt_id,
            Some(child.id()),
            Some(&marker),
            None,
        )?;
        if kind == ActionKind::WorkerTurn {
            store.cancel_run(id)?;
        } else {
            rusqlite::Connection::open(&store.db_path)?.execute(
                "UPDATE run_limits SET deadline_at='2000-01-01T00:00:00Z' WHERE run_id=?",
                [id],
            )?;
        }
        let recover = || success(f.workflow().args(["--resume-only", "--foreground"]));
        assert_eq!(recover()?["action"], "stopped");
        assert_eq!(
            store.list_attempts(id)?.last().unwrap().status,
            "dispatched"
        );
        assert!(child.wait()?.success());
        assert_eq!(recover()?["action"], "stopped");
        let attempts = store.list_attempts(id)?;
        let expected = if kind == ActionKind::ReviewerTurn {
            2
        } else {
            1
        };
        assert_eq!(attempts.len(), expected);
        assert_eq!(attempts.last().unwrap().attempt_id, attempt.attempt_id);
        assert_eq!(attempts.last().unwrap().status, "exited");
        assert_eq!(store.get_run(id)?.turns_used, expected as i64);
        if kind == ActionKind::ReviewerTurn {
            store.cancel_run(id)?;
        }
        let mut next = f.approved.clone();
        next["key"] = json!("next");
        fs::write(f.root.path().join("plan.json"), next.to_string())?;
        let receipt = success(&mut f.workflow())?;
        f.until_decision(receipt["run_id"].as_str().unwrap())?;
    }
    Ok(())
}

#[test]
fn workflow_completes_only_after_offline_worker_dod_and_review() -> Result<()> {
    complete_offline(false)
}

#[test]
fn detached_research_metric_retry_and_review_share_one_approved_workflow() -> Result<()> {
    complete_offline(true)
}

fn complete_offline(adaptive: bool) -> Result<()> {
    let _exclusive =
        cfg!(windows).then(|| WORKFLOWS.write().unwrap_or_else(PoisonError::into_inner));
    let mut f = Fixture::setup(
        &POLICY
            .replace("standard: offline", "standard: claude")
            .replace("reviewer: offline", "reviewer: codex"),
        None,
    )?;
    let root = f.root.path();
    // Reuse the subprocess experiment's restricted directory and role protocol.
    let name = if adaptive {
        "exp5-adaptive-repo"
    } else {
        "exp1-normal-repo"
    };
    let repo = root.join(name);
    fs::rename(root.join("repo"), &repo)?;
    let child = root.join(format!(
        "chaldea-experiment-child{}",
        env::consts::EXE_SUFFIX
    ));
    fs::copy(env!("CARGO_BIN_EXE_chaldea-experiments"), &child)?;
    for role in ["claude", "codex"] {
        #[cfg(windows)]
        fs::write(
            root.join(format!("{role}.cmd")),
            "@\"%~dp0chaldea-experiment-child.exe\" %*\r\n",
        )?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let shim = root.join(role);
            fs::write(
                &shim,
                "#!/bin/sh\nexec \"${0%/*}/chaldea-experiment-child\" \"$@\"\n",
            )?;
            fs::set_permissions(shim, fs::Permissions::from_mode(0o700))?;
        }
    }
    let git = resolve_binary("git", None).context("Missing git")?;
    let path = env::join_paths([root, Path::new(&git).parent().unwrap()])?;
    f.approved["tasks"].as_array_mut().unwrap().truncate(1);
    f.approved["tasks"][0]["dod_commands"] =
        json!([["git", "grep", "-F", "a + b", "--", "calc.rs"]]);
    let mut workflow = f.cli("workflow");
    if adaptive {
        let global = root.join("global");
        let host = root.join("host");
        fs::create_dir(&global)?;
        fs::create_dir(&host)?;
        fs::write(
            global.join("config.json"),
            r#"{"version":1,"memory_sources":"both"}"#,
        )?;
        workflow
            .arg("--settings-global")
            .arg(global)
            .arg("--settings-host")
            .arg(host);
        f.approved["deadline"] = json!("48h");
        f.approved["budget_retries"] = json!(1);
        let t = &mut f.approved["tasks"][0];
        t["title"] = json!("Research addition");
        t["spec"] = json!("Fix addition. Measure file bytes once; reduce the first correct version to at most 64 bytes.");
        t["optimize_on_miss"] = json!(true);
        t["dod_commands"]
            .as_array_mut()
            .unwrap()
            .push(json!([child, "--size-gate"]));
        t["knowledge"] = json!([
            {"source":"ai-memory","topic":"api","reference":"dec-7","fact":"Preserve calc signature"},
            {"source":"mnemosyne","topic":"api","reference":"calc-3","fact":"Preserve calc signature"}
        ]);
    }
    fs::write(root.join("plan.json"), f.approved.to_string())?;
    workflow
        .env("PATH", path)
        .env("PATHEXT", ".CMD;.EXE")
        .args([
            "--worktree",
            name,
            "--agents-md",
            &format!("{name}/AGENTS.md"),
            "--plan",
            "plan.json",
        ]);
    let start = success(&mut workflow)?;
    let id = start["run_id"].as_str().unwrap();
    let settled = |store: &StateStore| -> Result<bool> {
        Ok(!store.manager_present(id)? || !store.list_decisions(id, true)?.is_empty())
    };
    // Bound each expected worker exit and final settlement separately; heartbeats never extend a wait.
    let workers = if adaptive { 2usize } else { 1 };
    for index in 0..workers {
        let checkpoint = f.until(id, |store| {
            Ok(store
                .list_attempts(id)?
                .get(index)
                .is_some_and(|a| a.status == "exited")
                || settled(store)?)
        })?;
        let worker = &checkpoint["metrics"]["attempts"][index];
        assert_eq!(worker["role"], "worker", "{checkpoint}");
        assert_eq!(worker["status"], "exited", "{checkpoint}");
        assert_eq!(worker["outcome"], "succeeded", "{checkpoint}");
    }
    let snapshot = f.until(id, settled)?;
    assert_eq!(snapshot["status"], "completed", "{snapshot}");
    assert_eq!(snapshot["manager_present"], false, "{snapshot}");
    let report: Value = serde_json::from_slice(&fs::read(start["report"].as_str().unwrap())?)?;
    let end = &report["final_snapshot"];
    assert_eq!(end["status"], "completed", "{report}");
    if adaptive {
        assert_eq!(end["turns_used"], 3);
        assert_eq!(end["limits"]["retries_used"], 1);
        let plans = &end["metrics"]["turn_plans"];
        assert_eq!(plans[0]["plan"]["evidence"], "research");
        assert_eq!(plans[0]["plan"]["recall"]["facts"], 1);
        assert_eq!(plans[1]["plan"]["leaf"], "optimize");
        assert_eq!(plans[2]["plan"]["leaf"], "review");
        assert!(plans[2]["plan"].get("recall").is_none());
        assert!(!report.to_string().contains("Preserve calc signature"));
        assert!(fs::metadata(repo.join("calc.rs"))?.len() <= 64);
    } else {
        assert_eq!(end["turns_used"], 2);
    }
    let attempts = end["metrics"]["attempts"].as_array().unwrap();
    assert_eq!(attempts[0]["execution_v1"]["write_policy"], "path_rules");
    assert_eq!(
        attempts[0]["execution_v1"]["events"][0]["kind"],
        "turn.completed"
    );
    assert_eq!(
        attempts.last().unwrap()["execution_v1"]["write_policy"],
        "read_only"
    );
    assert_eq!(
        attempts.last().unwrap()["execution_v1"]["events"][0]["kind"],
        "model.responded"
    );
    let task = &end["tasks"][0];
    assert!(task["verified_rev"].is_string());
    assert_eq!(task["verified_rev"], task["reported_rev"]);
    assert_eq!(task["verified_rev"], task["pass_rev"]);
    assert!(fs::read_to_string(repo.join("calc.rs"))?.contains("a + b"));
    let stopped = success(workflow.args(["--resume-only", "--foreground"]))?;
    assert_eq!(stopped["action"], "stopped");
    assert_eq!(stopped["report"], start["report"]);
    if adaptive {
        f.approved["tasks"][0]["knowledge"][0]["fact"] = json!("other");
        fs::write(root.join("plan.json"), f.approved.to_string())?;
        refused(&mut workflow)?;
        assert_eq!(f.store()?.list_attempts(id)?.len(), 3);
    }
    Ok(())
}
