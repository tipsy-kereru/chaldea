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
fn session_controls_require_coordinator_and_external_state_while_reads_leave_no_traces(
) -> Result<()> {
    let tmp = fixture()?;
    let root = tmp.path();
    let repo = root.join("repo");
    let state = root.join("sessions");
    let call = |target: &Path, verb: &str| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_chaldea-runtime"));
        cmd.current_dir(&repo)
            .env_remove("CHALDEA_MANAGED_TURN")
            .arg("--state-dir")
            .arg(target)
            .args(["session", verb, "--run-id", "interactive", "--json"]);
        cmd
    };
    let args = [
        "--task-id",
        "7",
        "--role",
        "worker",
        "--surface",
        "orca-worker",
        "--handle",
        "dispatch-1",
    ];
    for verb in ["check", "list"] {
        assert!(!call(&state, verb).output()?.status.success());
    }
    let local = repo.join("private");
    assert!(!call(&local, "register")
        .args(args)
        .output()?
        .status
        .success());
    assert!(!local.exists());
    assert!(!call(&state, "register")
        .args(args)
        .env("CHALDEA_MANAGED_TURN", "1")
        .output()?
        .status
        .success());
    assert!(!state.exists());
    assert_eq!(
        success(call(&state, "register").args(args))?["state"],
        "open"
    );
    let snapshot = || -> Result<_> {
        let mut files = std::collections::BTreeMap::new();
        for file in fs::read_dir(&state)? {
            let path = file?.path();
            let meta = path.metadata()?;
            files.insert(
                path.clone(),
                (fs::read(path)?, meta.modified()?, meta.permissions()),
            );
        }
        Ok((state.metadata()?.permissions(), files))
    };
    let linked = repo.join("untrusted.sqlite");
    fs::hard_link(state.join(DEFAULT_DB_FILENAME), &linked)?;
    assert!(!call(&state, "sweep").output()?.status.success());
    fs::remove_file(linked)?;
    let before = snapshot()?;
    for verb in ["reconcile", "sweep"] {
        let mut cmd = call(&state, verb);
        if verb == "reconcile" {
            cmd.args(["--handle", "dispatch-1"]);
        }
        let out = cmd
            .args(["--task-id", "7"])
            .env("CHALDEA_MANAGED_TURN", "1")
            .output()?;
        assert!(String::from_utf8_lossy(&out.stderr).contains("Managed turns cannot"));
    }
    assert_eq!(
        success(call(&state, "list").env("CHALDEA_MANAGED_TURN", "1"))?[0]["state"],
        "open"
    );
    assert_eq!(
        success(&mut call(&state, "check"))?["open_active_sessions"],
        1
    );
    let blocked = call(&state, "check").arg("--final").output()?;
    assert_eq!(blocked.status.code(), Some(1));
    assert_eq!(
        serde_json::from_slice::<Value>(&blocked.stdout)?["passed"],
        false
    );
    assert_eq!(snapshot()?, before);
    success(call(&state, "register").args([
        "--task-id",
        "7",
        "--role",
        "helper",
        "--surface",
        "orca-worker",
        "--handle",
        "dispatch-2",
    ]))?;
    let reconcile = |handle: &[&str]| {
        call(&state, "reconcile")
            .args(["--task-id", "7"])
            .args(handle)
            .output()
    };
    assert_eq!(reconcile(&[])?.status.code(), Some(2));
    assert!(!reconcile(&["--handle", "missing"])?.status.success());
    assert!(reconcile(&["--handle", "dispatch-1"])?.status.success());
    let rows = success(&mut call(&state, "list"))?;
    let status = |id: &str| {
        rows.as_array()
            .unwrap()
            .iter()
            .find(|s| s["handle"] == id)
            .unwrap()["state"]
            .clone()
    };
    assert_eq!(status("dispatch-1"), "reconciled");
    assert_eq!(status("dispatch-2"), "open");
    let db = rusqlite::Connection::open(state.join(DEFAULT_DB_FILENAME))?;
    db.execute("DROP TABLE owned_sessions", [])?;
    drop(db);
    let legacy = snapshot()?;
    assert!(!call(&state, "list").output()?.status.success());
    assert_eq!(snapshot()?, legacy);
    let out = Command::new(env!("CARGO_BIN_EXE_chaldea-runtime"))
        .current_dir(&repo)
        .arg("--state-dir")
        .arg(&state)
        .args(["verify", "--worktree", ".", "--run-id", "interactive"])
        .output()?;
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--dossier"));
    Ok(())
}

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
        success(
            cli(root, id, "start")
                .args(START)
                .args(["--deadline", "1h"]),
        )?;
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
