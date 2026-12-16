//! Exercise event gates against a real local store without starting a harness or probing Orca.
use anyhow::{ensure, Result};
use chaldea_runtime::disk_gate::git_command;
use chaldea_runtime::models::ActionKind;
use chaldea_runtime::store::{StateStore, DEFAULT_DB_FILENAME};
use serde_json::{json, Value};
use std::{fs, path::Path, process::Command};

fn fixture() -> Result<tempfile::TempDir> {
    let tmp = tempfile::tempdir()?;
    let repo = tmp.path().join("repo");
    fs::create_dir(&repo)?;
    for args in [
        &["init"][..],
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.org",
            "-c",
            "commit.gpgSign=false",
            "commit",
            "--allow-empty",
            "-m",
            "baseline",
        ],
    ] {
        let out = git_command().current_dir(&repo).args(args).output()?;
        ensure!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    fs::write(
        tmp.path().join("tasks.json"),
        r#"[{"task_id":7,"title":"Consumer","spec":"Use the artifact"}]"#,
    )?;
    Ok(tmp)
}

fn cli(root: &Path, run: &str, command: &str) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_chaldea-runtime"));
    cmd.current_dir(root)
        .env("ORCA_CLI_COMMAND", root.join("no-orca-here"))
        .args(["--state-dir", "state", command, "--run-id", run]);
    cmd
}

fn success(cmd: &mut Command) -> Result<Value> {
    let out = cmd.output()?;
    ensure!(
        out.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(serde_json::from_slice(&out.stdout)?)
}

const START: [&str; 4] = ["--worktree", "repo", "--spec", "tasks.json"];
const EVENT: [&str; 4] = ["--task-id", "7", "--event-id", "job-42"];

#[test]
fn event_gates_survive_cli_restarts_and_signal_under_watch_lock() -> Result<()> {
    let tmp = fixture()?;
    let root = tmp.path();
    for kind in ["build", "test", "ci"] {
        let run = |command| cli(root, kind, command);
        success(run("start").args(START).args(["--deadline", "1h"]))?;
        let store = StateStore::open(&root.join("state"), &[], DEFAULT_DB_FILENAME, false)?;
        let register = || {
            let mut cmd = run("wait-for");
            cmd.args(EVENT).args(["--kind", kind]);
            cmd
        };
        let lock = store.manager_lock(kind)?;
        assert_eq!(register().output()?.status.code(), Some(1));
        drop(lock);
        assert_eq!(success(&mut register())?["changed"], true);
        assert_eq!(success(&mut register())?["changed"], false);

        let status = || success(run("status").args(["--no-orca-probe", "--json"]));
        let snap = status()?;
        let waits = snap["waits"].as_array().unwrap();
        assert_eq!(waits.len(), 1);
        assert_eq!(waits[0]["task_id"], 7);
        assert_eq!(waits[0]["kind"], kind);
        assert_eq!(waits[0]["event_id"], "job-42");
        let text = run("status").arg("--no-orca-probe").output()?;
        assert!(text.status.success());
        assert!(String::from_utf8(text.stdout)?.contains("event=job-42"));

        let _watch = store.manager_lock(kind)?;
        assert_eq!(success(run("signal").args(EVENT))?["changed"], true);
        assert_eq!(success(run("signal").args(EVENT))?["changed"], false);
        let released = status()?;
        assert_eq!(released["waits"], json!([]));
        assert_eq!(released["turns_used"], 0);
    }
    Ok(())
}

#[test]
fn only_fresh_tasks_in_active_runs_with_deadlines_accept_gates() -> Result<()> {
    let tmp = fixture()?;
    let root = tmp.path();
    let rejected = |id| -> Result<()> {
        let out = cli(root, id, "wait-for")
            .args(EVENT)
            .args(["--kind", "build"])
            .output()?;
        assert_eq!(out.status.code(), Some(1), "{id}: {out:?}");
        Ok(())
    };
    rejected("missing")?;
    let signal = cli(root, "missing", "signal").args(EVENT).output()?;
    assert_eq!(signal.status.code(), Some(1));
    assert!(!root.join("state").exists());

    success(cli(root, "unbounded", "start").args(START))?;
    rejected("unbounded")?;
    for id in ["scheduled", "cancelled"] {
        success(cli(root, id, "start").args(START).args(["--deadline", "1h"]))?;
    }
    let invalid = cli(root, "scheduled", "wait-for")
        .args(EVENT)
        .args(["--kind", "unknown"])
        .output()?;
    assert_eq!(invalid.status.code(), Some(2));
    let store = StateStore::open(&root.join("state"), &[], DEFAULT_DB_FILENAME, false)?;
    assert!(store
        .schedule_action("scheduled", 1, 7, ActionKind::WorkerTurn, None, None)?
        .is_some());
    rejected("scheduled")?;
    success(&mut cli(root, "cancelled", "cancel"))?;
    rejected("cancelled")?;
    Ok(())
}
