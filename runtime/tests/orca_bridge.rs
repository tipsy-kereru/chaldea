//! Exercise the shipped CLI with a real external store and no live Orca or harness session.
use anyhow::{ensure, Result};
use chaldea_runtime::disk_gate::git_command;
use chaldea_runtime::models::{ActionKind, DeliveryOptions, DeliveryOutcome, RunStatus, TaskSpec};
use chaldea_runtime::orca_bridge::{observe_run_snapshot, OrcaReadiness};
use chaldea_runtime::store::{StateStore, DEFAULT_DB_FILENAME};
use serde_json::{json, Value};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn cli(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_chaldea-runtime"))
        .current_dir(root)
        .env("ORCA_CLI_COMMAND", root.join("no-orca-here"))
        .env("GIT_DIR", root.join("wrong.git"))
        .env("GIT_WORK_TREE", root.join("wrong-tree"))
        .env("GIT_INDEX_FILE", root.join("wrong-index"))
        .args(["--state-dir", "state"])
        .args(args)
        .output()
        .unwrap()
}

fn cli_json(root: &Path, args: &[&str]) -> Result<Value> {
    let out = cli(root, args);
    ensure!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(serde_json::from_slice(&out.stdout)?)
}

const POLICY: &str = "<!-- chaldea-harness:start -->\n\
    - coordinator: codex · gpt-5 · high\n\
    - worker light: claude · haiku · low\n\
    - worker standard: claude · sonnet · medium\n\
    - worker hard: claude · opus · high\n\
    - reviewer: codex · gpt-5 · high\n\
    - approval: ask\n\
    <!-- chaldea-harness:end -->\n";

#[test]
fn cli_start_status_cancel_export_and_readonly_no_create() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let repo = root.join("repo");
    fs::create_dir(&repo)?;
    fs::write(repo.join("a.txt"), "initial\n")?;
    fs::write(repo.join("AGENTS.md"), POLICY)?;
    for args in [
        &["init"][..],
        &["add", "a.txt", "AGENTS.md"],
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.org",
            "-c",
            "commit.gpgSign=false",
            "commit",
            "-m",
            "init",
        ],
    ] {
        let out = git_command().args(args).current_dir(&repo).output()?;
        ensure!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    fs::write(
        root.join("spec.json"),
        json!({"tasks":[{
            "task_id": 1, "title": "Fix a.txt", "spec": "Update a.txt",
            "allowed_paths": ["a.txt"], "dod_commands": [["git", "status", "--short"]]
        }]})
        .to_string(),
    )?;
    for invalid in [
        "..",
        "../outside",
        "nested/run",
        r"nested\run",
        "run:stream",
    ] {
        let out = cli(
            root,
            &[
                "start",
                "--worktree",
                "repo",
                "--spec",
                "spec.json",
                "--run-id",
                invalid,
            ],
        );
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("Invalid run ID"));
        assert!(!root.join("state").exists());
    }
    let preflight = cli(
        root,
        &[
            "preflight",
            "--worktree",
            "missing",
            "--role",
            "reviewer",
            "--harness",
            "agy",
            "--check-auth",
        ],
    );
    assert_eq!(preflight.status.code(), Some(1));
    let probes: Value = serde_json::from_slice(&preflight.stdout)?;
    assert_eq!(probes["preflight"][0]["ok"], false);
    assert_eq!(probes["preflight"][0]["role"], "reviewer");
    assert_eq!(probes["resources"]["ok"], false);
    let host = root.join("host");
    let global = root.join("global");
    fs::create_dir(&host)?;
    fs::create_dir(&global)?;
    fs::write(
        host.join("host.json"),
        r#"{"version":1,"min_cpu_threads":65535}"#,
    )?;
    let preview = cli(
        root,
        &[
            "preflight",
            "--worktree",
            "repo",
            "--harness",
            "omp",
            "--role",
            "worker",
            "--settings-global",
            global.to_str().unwrap(),
            "--settings-host",
            host.to_str().unwrap(),
        ],
    );
    assert_eq!(preview.status.code(), Some(1));
    let preview: Value = serde_json::from_slice(&preview.stdout)?;
    assert_eq!(preview["resources"]["ok"], false);
    assert_eq!(preview["harness_skipped"], "resources_blocked");
    assert_eq!(preview["resources"]["required"]["cpu_threads"], 65535);
    assert!(preview["resources"]["reason"]
        .as_str()
        .unwrap()
        .to_lowercase()
        .contains("cpu"));
    assert!(!host.join("runtime-slots-v1").exists());
    assert!(!root.join("state").exists());
    let status = ["status", "--run-id", "cli-1", "--no-orca-probe", "--json"];
    assert!(!cli(&repo, &status).status.success());
    assert!(!repo.join("state").exists());
    fs::create_dir(repo.join("nested"))?;
    assert!(git_command()
        .current_dir(root)
        .args(["init", "--bare", "bare"])
        .output()?
        .status
        .success());
    for invalid in ["repo/nested", "repo/.git", "bare"] {
        let rejected = cli(
            root,
            &[
                "preflight",
                "--worktree",
                invalid,
                "--settings-global",
                global.to_str().unwrap(),
                "--settings-host",
                host.to_str().unwrap(),
            ],
        );
        assert_eq!(rejected.status.code(), Some(1));
        let rejected: Value = serde_json::from_slice(&rejected.stdout)?;
        assert_eq!(
            rejected["resources"]["reason"],
            "Expected a Git worktree root"
        );
        assert_eq!(rejected["harness_skipped"], "resources_blocked");
    }
    let nested = cli(
        root,
        &["start", "--worktree", "repo/nested", "--spec", "spec.json"],
    );
    assert!(!nested.status.success());
    assert!(!root.join("state").exists());
    let started = cli_json(
        root,
        &[
            "start",
            "--worktree",
            "repo",
            "--spec",
            "spec.json",
            "--run-id",
            "cli-1",
        ],
    )?;
    assert_eq!(started["task_count"], 1);
    let snap = cli_json(root, &status)?;
    assert_eq!(snap["status"], "active");
    assert_eq!(snap["base_rev"], started["base_rev"]);
    assert!(snap["orca"].is_null());
    assert_eq!(snap["recovery"]["route"], "resume_original");
    let slots = cli_json(root, &["slots", "--run-id", "cli-1"])?;
    assert_eq!(slots["configured"], false);
    assert_eq!(slots["slots"], json!([]));
    let insights = cli_json(root, &["insights", "--run-id", "cli-1"])?;
    assert_eq!(insights["runs"], 1);
    assert_eq!(insights["quality"]["completion_rate"], 0.0);
    assert!(insights["quality"]["cost_per_success_usd"].is_null());
    assert_eq!(insights["recommendations"][0]["action"], "abstain");
    assert!(!cli(
        root,
        &["slots", "--run-id", "cli-1", "--release", "../state"]
    )
    .status
    .success());
    let text = cli(root, &status[..4]);
    assert!(text.status.success());
    assert_eq!(
        String::from_utf8(text.stdout)?.lines().collect::<Vec<_>>(),
        [
            "Run cli-1: status=active epoch=1 turns=0/6 waiting=ready",
            "  recovery: resume_original — Recheck the original request, revision and limits; never create a replacement run",
            "  task 1 (Fix a.txt): ready round=0",
        ]
    );
    fs::write(root.join("external.md"), POLICY)?;
    let resumed = cli_json(
        root,
        &[
            "resume",
            "--run-id",
            "cli-1",
            "--agents-md",
            "external.md",
            "--max-steps",
            "0",
            "--owner-id",
            "new-owner",
        ],
    )?;
    assert_eq!(resumed["epoch"], 2);
    assert_eq!(resumed["steps"], json!([]));
    assert_eq!(resumed["final_snapshot"]["owner_id"], "new-owner");
    assert!(resumed["final_snapshot"]["orca"].is_null());

    // Python 0.12 stored Windows subprocess DWORDs as positive SQLite INTEGERs.
    let store = StateStore::open(&root.join("state"), &[], DEFAULT_DB_FILENAME, false)?;
    let id = "cli-1";
    let action = store
        .schedule_action(id, 2, 1, ActionKind::WorkerTurn, None, None)?
        .unwrap();
    let (_, attempt) = store.dispatch_action(
        id,
        2,
        action.action_id,
        "worker",
        "claude",
        "sonnet",
        "medium",
        None,
    )?;
    store.reconcile_action(id, 2, action.action_id, Some(true), 0.0)?;
    store.receive_delivery_and_schedule(
        id,
        2,
        1,
        1,
        DeliveryOutcome::WorkerExited,
        DeliveryOptions {
            attempt_id: Some(attempt.attempt_id),
            rev: started["base_rev"].as_str(),
            exit_code: Some(3_221_225_786),
            ..Default::default()
        },
    )?;
    store.mark_delivery_acked(id, 2, 1)?;
    let resumed = cli_json(
        root,
        &[
            "resume",
            "--run-id",
            id,
            "--agents-md",
            "repo/AGENTS.md",
            "--max-steps",
            "0",
        ],
    )?;
    assert_eq!(resumed["epoch"], 3);
    assert_eq!(resumed["steps"], json!([]));
    assert_eq!(resumed["final_snapshot"]["turns_used"], 1);
    assert_eq!(store.list_attempts(id)?[0].exit_code, Some(3_221_225_786));
    assert!(!root.join("wrong-index").exists());
    let cancelled = cli_json(root, &["cancel", "--run-id", "cli-1"])?;
    assert_eq!(cancelled["status"], "cancelled");
    let stopped = cli_json(root, &status)?;
    assert_eq!(stopped["waiting_reason"], "cancelled");
    assert_eq!(stopped["recovery"]["route"], "stopped");
    let exported = cli_json(
        root,
        &[
            "export-trace",
            "--run-id",
            "cli-1",
            "--output",
            "cli-trace.json",
        ],
    )?;
    assert_eq!(exported["trace_path"], "cli-trace.json");
    let trace: Value = serde_json::from_slice(&fs::read(root.join("cli-trace.json"))?)?;
    assert_eq!(trace["tasks"], json!([1]));
    Ok(())
}

#[test]
fn orca_probe_and_detach_never_cancels_run() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let repo = root.join("repo");
    fs::create_dir(&repo)?;
    let store = StateStore::new(&root.join("state"), &[&repo])?;
    let id = "run-orca";
    let task = TaskSpec {
        task_id: 1,
        title: "Task 1".into(),
        spec: "spec".into(),
        allowed_paths: vec!["a.txt".into()],
        dod_commands: vec![],
        verification: None,
        depends_on: vec![],
    };
    store.create_run(id, &repo, &repo, "head1", &[task], 3, 1.0, "mgr-1", None)?;
    let attached = cli_json(root, &["orca-attach", "--run-id", id])?;
    assert_eq!(attached["orca"]["attached"], true);
    assert_eq!(attached["orca"]["available"], false);
    assert!(store.get_run(id)?.orca_attached);
    let detached = cli_json(root, &["orca-detach", "--run-id", id])?;
    assert_eq!(detached["status"], RunStatus::Active.as_str());
    assert!(detached["orca"].is_null());
    assert!(!store.get_run(id)?.orca_attached);

    let action = store
        .schedule_action(id, 1, 1, ActionKind::WorkerTurn, None, None)?
        .unwrap();
    let (_, attempt) =
        store.dispatch_action(id, 1, action.action_id, "worker", "claude", "s", "m", None)?;
    let ready = OrcaReadiness {
        available: true,
        ready: true,
        app_running: true,
        runtime_reachable: true,
        binary: Some("/bin/orca".into()),
        reason: "ready".into(),
        ..Default::default()
    };
    let observe = || observe_run_snapshot(&store, id, true, Some(&ready));
    let unknown = observe()?;
    assert_eq!(unknown["waiting_reason"], "reconciling_unknown_actions:[1]");
    assert_eq!(unknown["active_worker"]["attempt_id"], attempt.attempt_id);
    assert_eq!(unknown["recovery"]["route"], "reconcile");
    let lease = store.manager_lock(id)?;
    assert_eq!(observe()?["recovery"]["route"], "observe");
    drop(lease);
    store.reconcile_action(id, 1, action.action_id, Some(true), 0.0)?;
    store.receive_delivery_and_schedule(id, 1, 1, 1, DeliveryOutcome::PermissionDenied, DeliveryOptions {
        attempt_id: Some(attempt.attempt_id),
        permission_request: Some(json!({"role":"worker", "requested_permission":"net", "target":"api", "reason":"blocked"})),
        ..Default::default()
    })?;
    let waiting = observe()?;
    assert_eq!(waiting["open_decisions"].as_array().unwrap().len(), 1);
    assert_eq!(waiting["waiting_reason"], "waiting_human_decisions:[1]");
    assert_eq!(waiting["recovery"]["route"], "resolve_decision");
    assert_eq!(waiting["orca"]["ready"], true);
    assert_eq!(waiting["orca"]["attached"], false);
    let summary = cli_json(root, &["decisions", "--run-id", id, "--json"])?;
    assert_eq!(summary["open_decisions"], waiting["open_decisions"]);
    let displayed = summary["open_decisions"][0]["decision_id"].to_string();
    let decide = [
        "decide",
        "--run-id",
        id,
        "--task-id",
        "1",
        "--decision-id",
        &displayed,
    ];
    assert_eq!(
        cli(
            root,
            &["decide", "--run-id", id, "--task-id", "1", "--approve"]
        )
        .status
        .code(),
        Some(2)
    );
    for options in [&["--approve", "--reject"][..], &[]] {
        let mut args = decide.to_vec();
        args.extend_from_slice(options);
        assert_eq!(cli(root, &args).status.code(), Some(2));
    }
    let mut wrong = decide.to_vec();
    wrong[6] = "999";
    wrong.push("--reject");
    assert!(!cli(root, &wrong).status.success());
    assert_eq!(observe()?["open_decisions"], summary["open_decisions"]);
    let mut args = decide.to_vec();
    args.extend(["--approve", "--note", "granted"]);
    let decision = cli_json(root, &args)?;
    assert_eq!(
        decision["decision_id"],
        summary["open_decisions"][0]["decision_id"]
    );
    assert!(!cli(root, &args).status.success());
    assert_eq!(decision["status"], "approved");
    assert_eq!(decision["note"], "granted");
    assert_eq!(observe()?["waiting_reason"], "ready");
    Ok(())
}
