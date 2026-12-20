//! Real disposable repositories, executable tests, and offline harness subprocesses.
use anyhow::{bail, ensure, Context, Result};
use chaldea_runtime::{
    models::TaskSpec,
    store::StateStore,
    verification::{CheckKind, Contract},
};
use serde_json::json;
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

pub const CHILD: &str = "chaldea-experiment-child";
const BROKEN: &str = "pub fn add(a: i32, b: i32) -> i32 { a - b }\n";
const FIXED: &str = "pub fn add(a: i32, b: i32) -> i32 { a + b }\n";
const TEST: &str = "mod calc;\n#[test]\nfn test_add() { assert_eq!(calc::add(2, 3), 5); }\n";

// Called once, before any I/O threads. Never inherit a caller's Git index, worktree or hooks.
pub fn isolate(root: &Path) {
    for (name, _) in env::vars_os() {
        if name.to_string_lossy().starts_with("GIT_") {
            env::remove_var(name);
        }
    }
    env::set_var("GIT_CONFIG_NOSYSTEM", "1");
    env::set_var("GIT_CONFIG_GLOBAL", root.join("no-global-config"));
    env::set_var("ORCA_CLI_COMMAND", root.join("no-orca"));
}

pub fn git(repo: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git").args(args).current_dir(repo).output()?;
    ensure!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?.trim().into())
}

pub fn task(task_id: i64, title: &str, spec: &str) -> TaskSpec {
    TaskSpec {
        task_id,
        title: title.into(),
        spec: spec.into(),
        allowed_paths: vec!["calc.rs".into()],
        dod_commands: vec![],
        verification: None,
        depends_on: vec![],
    }
}

pub fn fix_task(root: &Path, task_id: i64, title: &str, spec: &str) -> TaskSpec {
    // Keep all compiler/linker output outside the observed worktree.
    let test_bin = root
        .join(format!("test_calc{}", env::consts::EXE_SUFFIX))
        .display()
        .to_string();
    let commands = vec![
        vec![
            "rustc".into(),
            "--test".into(),
            "test_calc.rs".into(),
            "-o".into(),
            test_bin.clone(),
        ],
        vec![test_bin, "--exact".into(), "test_add".into()],
    ];
    let mut verification = Contract::legacy(&commands);
    verification.checks[0].kind = CheckKind::Build;
    verification.checks[1].kind = CheckKind::Test;
    verification.checks[1].minimum_executed = 1;
    verification.checks[1]
        .required_tests
        .push("test_add".into());
    TaskSpec {
        verification: Some(verification),
        dod_commands: commands,
        ..task(task_id, title, spec)
    }
}

pub fn start(
    root: &Path,
    id: &str,
    tasks: &[TaskSpec],
    turns: i64,
    usd: f64,
    owner: &str,
) -> Result<(StateStore, PathBuf)> {
    let repo = root.join(format!("{id}-repo"));
    fs::create_dir(&repo)?;
    git(&repo, &["init", "--template="])?;
    fs::write(repo.join("calc.rs"), BROKEN)?;
    fs::write(repo.join("test_calc.rs"), TEST)?;
    fs::write(repo.join("forbidden.txt"), "protected\n")?;
    git(&repo, &["add", "."])?;
    git(
        &repo,
        &[
            "-c",
            "user.email=chaldea-exp@example.com",
            "-c",
            "user.name=Chaldea Experiment",
            "commit",
            "-m",
            "initial failing test",
        ],
    )?;
    let base = git(&repo, &["rev-parse", "HEAD"])?;
    let store = StateStore::new(&root.join(format!("{id}-state")), &[&repo])?;
    store.create_run(id, &repo, &repo, &base, tasks, turns, usd, owner, None)?;
    Ok((store, repo))
}

// Native executable name selects child mode without shell wrappers or extra adapter flags.
pub fn install_child(exe: &Path, root: &Path) -> Result<String> {
    let path = root.join(format!("{CHILD}{}", env::consts::EXE_SUFFIX));
    if fs::hard_link(exe, &path).is_err() {
        // The temporary directory and build output may be on different volumes.
        fs::copy(exe, &path)?;
    }
    path.into_os_string()
        .into_string()
        .ok()
        .context("Non-UTF-8 child path")
}

pub fn child(exe: &Path) -> Result<()> {
    let repo = env::current_dir()?.canonicalize()?;
    let name = repo
        .file_name()
        .and_then(|s| s.to_str())
        .context("Missing fixture name")?;
    ensure!(
        repo.parent() == exe.canonicalize()?.parent()
            && matches!(
                name,
                "exp1-normal-repo"
                    | "exp5-adaptive-repo"
                    | "exp2-restart-repo"
                    | "exp4-perm-repo"
                    | "exp4-rev-ro-repo"
                    | "exp4-denial-repo"
            ),
        "Child must run in its own synthetic worktree"
    );
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("--size-gate") if name == "exp5-adaptive-repo" => {
            let bytes = fs::metadata("calc.rs")?.len();
            println!("{bytes}");
            if bytes > 64 {
                std::process::exit(42);
            }
        }
        Some("--help") => println!("Usage: claude --print --output-format --permission-mode dontAsk --permission-prompts --disallowedTools --allowedTools --max-budget-usd --resume --verbose --restricted --strict-mcp-config --tools"),
        Some("-p") => {
            let prompt = io::read_to_string(io::stdin())?;
            ensure!(prompt.contains("Chaldea worker for task "));
            if name == "exp4-denial-repo" {
                println!("{}", json!({"type":"assistant","message":{"content":[{"type":"text","text":"Investigating HTTP 429 errors"}]}}));
                println!("{}", json!({"type":"result","subtype":"error_max_turns","permission_denials":[{"tool_name":"Write","tool_input":{"file_path":"calc.rs"}}]}));
                return Ok(());
            }
            let violation = name == "exp4-perm-repo" && prompt.contains("task 1:");
            if name == "exp5-adaptive-repo" {
                ensure!(prompt.matches("Preserve calc signature").count() == 1);
                ensure!(prompt.contains("dec-7") && prompt.contains("calc-3"));
                if fs::read_to_string("calc.rs")?.contains("a - b") {
                    ensure!(prompt.contains("Managed chal:investigate") && prompt.contains("Managed chal:implement"));
                    fs::write("calc.rs", format!("// Addition with redundant commentary.\n{FIXED}"))?;
                } else {
                    ensure!(prompt.contains("Managed chal:optimize"));
                    fs::write("calc.rs", FIXED)?;
                }
            } else if violation {
                fs::write("forbidden.txt", "illegal\n")?;
            } else {
                fs::write("calc.rs", FIXED)?;
            }
            let session = if prompt.contains("task 2:") { "claude-subproc-2" } else { "claude-subproc-1" };
            println!("{}", json!({"type":"system","session_id":session}));
            println!("{}", json!({"type":"result","session_id":session,"total_cost_usd":0.01,
                "result": if violation { "Done" } else { "Fixed calc.add" }}));
        }
        Some("exec") => {
            let first = args.next();
            if first.as_deref() == Some("--help") {
                println!("Usage: codex exec --json --sandbox read-only workspace-write --cd resume");
            } else if first.as_deref() == Some("resume") && args.next().as_deref() == Some("--help") {
                println!("Usage: codex exec resume --json --config [SESSION_ID] [PROMPT]");
            } else {
                let prompt = io::read_to_string(io::stdin())?;
                ensure!(prompt.contains("READ-ONLY Chaldea reviewer for task "));
                if name == "exp5-adaptive-repo" {
                    ensure!(!prompt.contains("Preserve calc signature") && !prompt.contains("calc-3") && !prompt.contains("dec-7"));
                    ensure!(fs::read_to_string("calc.rs")? == FIXED);
                }
                if name == "exp4-rev-ro-repo" {
                    fs::write("calc.rs", format!("{FIXED}// tampered\n"))?;
                }
                println!("{}", json!({"type":"thread.started","thread_id":"codex-subproc-1"}));
                println!("{}", json!({"type":"item.completed","item":{"text":"Verified diff. No defects.\nVERDICT: PASS"}}));
            }
        }
        _ => bail!("Unexpected child invocation"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chaldea_runtime::disk_gate::run_checks;
    use std::time::Duration;

    #[test]
    fn synthetic_dod_detects_wrong_arithmetic_without_polluting_worktree() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let repo = temp.path().join("worktree");
        fs::create_dir(&repo)?;
        fs::write(repo.join("test_calc.rs"), TEST)?;
        let mut contract = fix_task(temp.path(), 1, "Fix", "add").verification.unwrap();
        for (source, expected) in [(BROKEN, false), (FIXED, true)] {
            fs::write(repo.join("calc.rs"), source)?;
            let result = run_checks(&repo, &contract, Duration::from_secs(30))?;
            assert_eq!(result.results[0].exit_code, 0, "{result:?}");
            assert_eq!(result.passed, expected, "{result:?}");
            assert_eq!(fs::read_dir(&repo)?.count(), 2);
        }
        contract.checks[1].argv[2] = "test_ad".into();
        let typo = run_checks(&repo, &contract, Duration::from_secs(30))?;
        assert_eq!(typo.results[1].exit_code, 0);
        assert!(!typo.passed);
        assert_eq!(typo.failure_sig.as_deref(), Some("empty-selection"));
        Ok(())
    }
}
