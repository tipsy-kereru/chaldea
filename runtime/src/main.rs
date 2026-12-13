//! Command-line interface for the optional single-host unattended run manager.
use anyhow::{ensure, Context, Result};
use chaldea_runtime::adapters::{
    parse_harness_policy, probe_agy_capabilities, probe_claude_capabilities,
    probe_codex_capabilities, resolve_binary, AgyAdapter, ClaudeAdapter, CodexAdapter,
    HarnessAdapter, PolicyParseError, RuntimePolicy,
};
use chaldea_runtime::decisions::{build_decision_summary, format_decision_table};
use chaldea_runtime::disk_gate::{git_command, snapshot_worktree};
use chaldea_runtime::models::{RunRecord, TaskSpec};
use chaldea_runtime::orca_bridge::{attach_orca, detach_orca, observe_run_snapshot};
use chaldea_runtime::store::{
    default_state_dir, resolve_git_common_root, validate_state_dir, StateStore, DEFAULT_DB_FILENAME,
};
use chaldea_runtime::supervisor::{validate_run_id, UnattendedSupervisor};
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
    about = "Optional single-host unattended run manager for Chaldea (Issue #9 / D032)"
)]
struct Cli {
    /// External state directory (must reside outside the repository/worktree)
    #[arg(long)]
    state_dir: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Persist an approved run and return its run_id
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
        #[arg(long)]
        owner_id: Option<String>,
    },
    /// Check installed harness unattended permission capabilities
    Preflight {
        #[arg(long)]
        worktree: PathBuf,
        #[arg(long, value_parser = ["claude", "codex", "agy", "all"], default_value = "all")]
        harness: String,
        #[arg(long, value_parser = ["worker", "reviewer"], default_value = "worker")]
        role: String,
        #[arg(long)]
        check_auth: bool,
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
        #[arg(long, value_parser = ["light", "standard", "hard"], default_value = "standard")]
        worker_tier: String,
        #[arg(long)]
        owner_id: Option<String>,
        #[arg(long, default_value_t = 20)]
        max_steps: usize,
        #[arg(long, default_value_t = 5.0)]
        stability_seconds: f64,
        #[arg(long)]
        check_auth: bool,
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
        specs.push(serde_json::from_value(item.take())?);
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

fn print_status(store: &StateStore, run_id: &str, snap: &Value) -> Result<()> {
    println!(
        "Run {run_id}: status={} epoch={} turns={}/{} waiting={}",
        snap["status"].as_str().unwrap(),
        snap["owner_epoch"],
        snap["turns_used"],
        snap["budget_max_turns"],
        snap["waiting_reason"].as_str().unwrap()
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
    let state_dir = cli.state_dir.unwrap_or_else(default_state_dir);
    // Only start may create a database. Every other run command must recheck isolation first.
    let existing = |id: &str| -> Result<(StateStore, RunRecord)> {
        let store = StateStore::open(&state_dir, &[], DEFAULT_DB_FILENAME, false)?;
        let run = store.validate_run_isolation(id, &[])?;
        Ok((store, run))
    };
    let output = match cli.command {
        Command::Preflight {
            worktree,
            harness,
            role,
            check_auth,
        } => {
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
            println!("{:#}", json!({"preflight": results}));
            return Ok(if results.iter().all(|r| r.ok) {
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
            owner_id: owner,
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
            let run = store.create_run(
                &id,
                repo_root,
                &worktree,
                &snap.rev_id,
                &specs,
                budget_turns,
                budget_usd,
                &owner_id(owner),
                settings_global.as_deref().zip(settings_host.as_deref()),
            )?;
            json!({"run_id": run.run_id, "owner_epoch": run.owner_epoch, "base_rev": run.base_rev,
                   "state_dir": store.state_dir, "task_count": specs.len()})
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
            approve,
            note,
            ..
        } => {
            let (store, _) = existing(&run_id)?;
            let decision = store.resolve_decision(&run_id, task_id, approve, &note)?;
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
            worker_tier,
            owner_id: owner,
            max_steps,
            stability_seconds,
            check_auth,
        } => {
            let (store, run) = existing(&run_id)?;
            let policy = load_baseline_policy(
                &agents_md,
                Path::new(&run.worktree_path),
                &run.base_rev,
                &worker_tier,
            )?;
            let mut adapters: HashMap<String, Box<dyn HarnessAdapter>> = HashMap::new();
            adapters.insert(
                "claude".into(),
                Box::new(ClaudeAdapter::new(&policy.approval, check_auth)),
            );
            adapters.insert("codex".into(), Box::new(CodexAdapter::new(check_auth)));
            adapters.insert(
                "agy".into(),
                Box::new(AgyAdapter::new(&policy.approval, check_auth)),
            );
            let interval = Duration::try_from_secs_f64(stability_seconds)?;
            let mut supervisor = UnattendedSupervisor::new(&store, adapters, policy, interval);
            let rec = supervisor.resume_and_reconcile(&run_id, &owner_id(owner))?;
            let steps = supervisor.run_until_idle(&run_id, rec.epoch, max_steps)?;
            let mut result =
                json!({"run_id": run_id, "epoch": rec.epoch, "reconcile_notes": rec.notes});
            result["steps"] = steps
                .into_iter()
                .map(|s| {
                    json!({
                        "status": s.run_status, "progressed": s.progressed, "notes": s.notes,
                    })
                })
                .collect();
            result["final_snapshot"] = observe_run_snapshot(&store, &run_id, false, None)?;
            result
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
