//! Issue #9 experiments. Only the normal run can use live harnesses, by explicit opt-in.
use anyhow::{ensure, Context, Result};
use chaldea_runtime::{
    adapters::{
        AgyAdapter, ClaudeAdapter, CodexAdapter, HarnessAdapter, RoleBinding, RuntimePolicy,
    },
    models::RunStatus,
    store::StateStore,
    supervisor::UnattendedSupervisor,
    trace_export::{replay_with_lean_checker, write_runtime_trace},
};
use clap::Parser;
use serde_json::{json, Value};
use std::{collections::HashMap, env, path::Path, process::ExitCode, time::Duration};

#[path = "../../experiments/ablation.rs"]
mod ablation;
#[path = "../../experiments/fixture.rs"]
mod fixture;
#[path = "../../experiments/resume.rs"]
mod resume;
#[path = "../../experiments/safety.rs"]
mod safety;
#[path = "../../experiments/scoring.rs"]
mod scoring;

#[derive(Parser)]
#[command(about = "Run isolated runtime experiments or score paired observations offline")]
struct Args {
    /// Local subprocesses by default. Live may incur charges. Scoring only reads JSON from stdin.
    #[arg(long, default_value = "subprocess-cli", value_parser = ["subprocess-cli", "live", "score-resume", "score-ablation"])]
    mode: String,
    #[arg(long, default_value = "claude-codex", value_parser = ["claude-codex", "agy"])]
    live_harness: String,
    #[arg(long, default_value = "gemini-4-hydrogen-low")]
    agy_model: String,
    #[arg(long, default_value = "low")]
    agy_effort: String,
    #[arg(long, default_value_t = 0.0)]
    stability_seconds: f64,
    #[arg(long, default_value_t = 1.0)]
    budget_usd: f64,
}

type Adapters = HashMap<String, Box<dyn HarnessAdapter>>;

fn binding(harness: &str, model: &str, effort: &str) -> RoleBinding {
    RoleBinding {
        harness: harness.into(),
        model: model.into(),
        effort: effort.into(),
    }
}

fn claude_codex(child: Option<&str>, model: &str) -> (Adapters, RuntimePolicy) {
    let mut claude = ClaudeAdapter::new("auto", child.is_none());
    let mut codex = CodexAdapter::new(child.is_none());
    claude.binary = child.map(str::to_owned);
    codex.binary = child.map(str::to_owned);
    let mut adapters = Adapters::new();
    adapters.insert("claude".into(), Box::new(claude));
    adapters.insert("codex".into(), Box::new(codex));
    let policy = RuntimePolicy {
        coordinator: binding("codex", model, "default"),
        worker: binding("claude", model, "default"),
        reviewer: binding("codex", model, "default"),
        ..Default::default()
    };
    (adapters, policy)
}

fn replay(store: &StateStore, id: &str) -> Result<Value> {
    let trace = write_runtime_trace(store, id, &store.state_dir.join("trace.json"), None)?;
    let checker = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("formal/.lake/build/bin")
        .join(format!("chaldea-trace{}", env::consts::EXE_SUFFIX));
    if !checker.is_file() {
        return Ok(
            json!({"checked":false,"reason":format!("checker absent at {}", checker.display())}),
        );
    }
    let output = replay_with_lean_checker(&trace, &checker)?;
    ensure!(
        output.status.success(),
        "Lean trace replay failed for {id}: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout)?;
    ensure!(
        parsed.get("firstDivergence") == Some(&Value::Null),
        "Lean divergence for {id}: {parsed}"
    );
    Ok(json!({"checked":true,"result":parsed}))
}

fn normal(root: &Path, args: &Args, interval: Duration, child: &str) -> Result<Value> {
    const ID: &str = "exp1-normal";
    let task = fixture::fix_task(
        root,
        1,
        "Fix failing test_add",
        "Fix add(a, b) in calc.rs so test_calc.rs passes. Edit only calc.rs.",
    );
    let (store, repo) = fixture::start(root, ID, &[task], 4, args.budget_usd, "exp1-mgr")?;
    let live = args.mode == "live";
    let agy = live && args.live_harness == "agy";
    let (adapters, policy) = if agy {
        let mut adapters = Adapters::new();
        adapters.insert(
            "agy".into(),
            Box::new(AgyAdapter {
                timeout_seconds: 180.0,
                ..AgyAdapter::new("auto", true)
            }),
        );
        let role = binding("agy", &args.agy_model, &args.agy_effort);
        (
            adapters,
            RuntimePolicy {
                coordinator: role.clone(),
                worker: role.clone(),
                reviewer: role,
                ..Default::default()
            },
        )
    } else {
        claude_codex((!live).then_some(child), "harness-default")
    };
    if live {
        let allowed = ["calc.rs".to_owned()];
        let worker = adapters[&policy.worker.harness].preflight("worker", &repo, &allowed);
        let reviewer = adapters[&policy.reviewer.harness].preflight("reviewer", &repo, &allowed);
        if !worker.ok || !reviewer.ok {
            let label = if agy { "Live agy" } else { "Live" };
            return Ok(json!({
                "experiment":"exp1_normal", "status":"BLOCKED", "live_harness":args.live_harness,
                "reason":format!("{label} preflight failed: worker={}; reviewer={}", worker.reason, reviewer.reason)
            }));
        }
    }
    let mut sup = UnattendedSupervisor::new(&store, adapters, policy, interval);
    sup.run_until_idle(ID, 1, 50)?;
    let run = store.get_run(ID)?;
    ensure!(
        run.status == RunStatus::Completed,
        "Expected COMPLETED, got {} (tasks={:?}, decisions={:?})",
        run.status,
        store.list_tasks(ID)?,
        store.list_decisions(ID, false)?
    );
    ensure!(run.completions == 1 && store.list_decisions(ID, true)?.is_empty());
    let mut result = json!({
        "experiment":"exp1_normal", "status":"PASS", "prompts_required":0,
        "completions":run.completions, "turns_used":run.turns_used,
        "lean_replay":replay(&store, ID)?,
    });
    if live {
        result["live_harness"] = json!(args.live_harness);
    }
    if agy {
        let attempts = store.list_attempts(ID)?;
        let sessions = |role: &str| {
            attempts
                .iter()
                .filter(|a| a.role == role)
                .filter_map(|a| a.session_id.as_deref())
                .filter(|id| !id.is_empty())
                .collect::<Vec<_>>()
        };
        let worker = sessions("worker");
        let reviewer = sessions("reviewer");
        ensure!(
            !worker.is_empty() && !reviewer.is_empty(),
            "Missing live session IDs"
        );
        ensure!(
            worker.iter().all(|id| !reviewer.contains(id)),
            "Reviewer reused worker session!"
        );
        result["model"] = json!(args.agy_model);
        result["worker_session_id"] = json!(worker.last());
        result["reviewer_session_id"] = json!(reviewer.last());
    }
    Ok(result)
}

fn main() -> Result<ExitCode> {
    let exe = env::current_exe()?;
    if exe.file_stem().is_some_and(|name| name == fixture::CHILD) {
        fixture::child(&exe)?;
        return Ok(ExitCode::SUCCESS);
    }
    let args = Args::parse();
    if matches!(args.mode.as_str(), "score-resume" | "score-ablation") {
        let input = std::io::stdin().lock();
        let result = if args.mode == "score-resume" {
            resume::score(input)?
        } else {
            ablation::score(input)?
        };
        println!("{}", serde_json::to_string_pretty(&result)?);
        return Ok(ExitCode::SUCCESS);
    }
    let interval = Duration::try_from_secs_f64(args.stability_seconds)
        .context("Invalid stability interval")?;
    ensure!(
        args.budget_usd.is_finite() && args.budget_usd >= 0.0,
        "Invalid USD budget"
    );
    let root = tempfile::tempdir()?;
    let root = root.path();
    fixture::isolate(root);
    let child = fixture::install_child(&exe, root)?;
    // Do not put a live worker in the same scratch tree as the local executables and DBs.
    let first = if args.mode == "live" {
        let live = tempfile::tempdir()?;
        normal(live.path(), &args, interval, &child)?
    } else {
        normal(root, &args, interval, &child)?
    };
    let results = [
        first,
        safety::restart(root, &child, interval)?,
        safety::duplicate_delivery(root)?,
        safety::permissions_and_stop(root, &child, interval)?,
    ];
    let passed = results.iter().all(|r| r["status"] == "PASS");
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({"mode":args.mode,"experiments":results}))?
    );
    Ok(if passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
