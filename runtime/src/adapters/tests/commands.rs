use super::super::{agy::*, claude::build_claude_command, codex::build_codex_command};
use serde_json::Value;
use std::path::Path;

fn has(cmd: &[String], flag: &str) -> bool {
    cmd.iter().any(|arg| arg == flag)
}
fn settings(cmd: &[String]) -> Value {
    serde_json::from_str(&cmd[cmd.iter().position(|v| v == "--settings").unwrap() + 1]).unwrap()
}

#[test]
fn claude_reviewer_lockdown_and_flag_injection() {
    let command = |role, model, sid| {
        build_claude_command(
            "claude",
            role,
            model,
            "auto",
            Some(1.5),
            sid,
            &["calc.rs".into()],
        )
    };
    let reviewer = command("reviewer", "sonnet", None).unwrap();
    for flag in [
        "--restricted",
        "--strict-mcp-config",
        "--tools",
        "Read,Glob,Grep",
        "--permission-mode",
        "plan",
        "--disallowedTools",
        "Edit",
        "Write",
        "NotebookEdit",
        "Bash",
        "PowerShell",
        "WebFetch",
        "WebSearch",
        "Agent",
        "--permission-prompts",
        "none",
        "--max-budget-usd",
        "1.5000",
    ] {
        assert!(has(&reviewer, flag), "{flag}");
    }
    let worker = command("worker", "default", Some("session-1")).unwrap();
    assert!(has(&worker, "dontAsk") && !has(&worker, "acceptEdits"));
    assert!(has(&worker, "Read,Glob,Grep,Edit,Write"));
    assert!(has(&worker, "Bash") && has(&worker, "PowerShell"));
    assert!(has(&worker, "--allowedTools") && has(&worker, "Edit(/calc.rs)"));
    assert!(has(&worker, "--resume") && !has(&worker, "--model"));
    assert!(command("reviewer", "sonnet", Some("--dangerously-skip-permissions")).is_err());
    let too_long = "a".repeat(129);
    for bad in ["--bad", "bad model", "ok\n", "a\0b", &too_long] {
        assert!(command("worker", bad, None).is_err());
    }
}

#[test]
fn claude_write_rules_are_rooted_or_refused() {
    let command = |approval, paths: &[String]| {
        build_claude_command("claude", "worker", "default", approval, None, None, paths)
    };
    let cmd = command("auto", &["./src\\*.rs".into(), "tests/".into()]).unwrap();
    let allows = cmd.iter().position(|v| v == "--allowedTools").unwrap();
    assert!(has(&cmd[..allows], "Edit(/src/*.rs/**)"));
    assert!(has(&cmd[allows..], "Edit(/src/*.rs)"));
    assert!(has(&cmd[allows..], "Edit(/tests/**)"));
    for (scope, expected) in [("src/**/*", "Edit(/src/**)"), ("**/*", "Edit(/**)")] {
        let cmd = command("auto", &[scope.into()]).unwrap();
        let allowed = cmd.iter().position(|v| v == "--allowedTools").unwrap();
        assert_eq!(&cmd[allowed + 1..], [expected]);
        assert!(!cmd[..allowed].iter().any(|arg| arg.starts_with("Edit(")));
    }
    for path in [
        "../x",
        "/x",
        ".git/config",
        "a) Bash(*",
        "x,y",
        "a b",
        "a?",
        "[ab]",
        "*/",
    ] {
        assert!(command("auto", &[path.into()]).is_err(), "{path}");
    }
    for cmd in [command("auto", &[]), command("ask", &["calc.rs".into()])] {
        let cmd = cmd.unwrap();
        assert!(has(&cmd, "Read,Glob,Grep") && has(&cmd, "plan"));
        assert!(!has(&cmd, "--allowedTools"));
    }
}

#[test]
fn codex_sandbox_effort_resume_and_flag_injection() {
    let command = |role, model, sid, effort| {
        build_codex_command("codex", Path::new("repo"), role, model, sid, effort)
    };
    let reviewer = command("reviewer", "gpt-5", None, "high").unwrap();
    for flag in [
        "read-only",
        "approval_policy=\"never\"",
        "model_reasoning_effort=\"high\"",
    ] {
        assert!(has(&reviewer, flag));
    }
    let resume = command("worker", "gpt-5", Some("thr-99"), "default").unwrap();
    assert_eq!(&resume[..4], ["codex", "exec", "resume", "--json"]);
    assert!(has(&resume, "sandbox_mode=\"workspace-write\""));
    assert!(has(&resume, "approval_policy=\"never\""));
    assert_eq!(&resume[resume.len() - 2..], ["thr-99", "-"]);
    assert!(command(
        "reviewer",
        "gpt-5",
        Some("--dangerously-bypass-approvals-and-sandbox"),
        "high"
    )
    .is_err());
    assert!(command("worker", "--bad-flag", None, "high").is_err());
}

#[test]
fn agy_role_deny_rules_stdin_and_injection() {
    let command =
        |role, model, effort, sid| build_agy_command("agy", role, model, effort, "auto", sid, 0.3);
    let reviewer = command("reviewer", "gemini-4-hydrogen-low", "low", None).unwrap();
    for flag in [
        "--input-format",
        "--disable-slash-commands",
        "--sandbox",
        "--print-timeout",
        "1s",
    ] {
        assert!(has(&reviewer, flag));
    }
    assert!(!has(&reviewer, "--mode"));
    assert!(!reviewer
        .iter()
        .any(|s| s.starts_with("--print=") || s == "-p"));
    let review = settings(&reviewer);
    assert_eq!(review["enableTerminalSandbox"], true);
    let rules = review["permissions"]["deny"].as_array().unwrap();
    for rule in [
        "write_file(*)",
        "command(*)",
        "mcp(*)",
        "read_url(*)",
        "execute_url(*)",
    ] {
        assert!(rules.iter().any(|v| v == rule));
    }
    let worker = command(
        "worker",
        "gemini-4-carbon-low",
        "low",
        Some("4473879e-1aa2-4cdf-915e-852fe41900f5"),
    )
    .unwrap();
    assert!(has(&worker, "--mode") && has(&worker, "auto") && has(&worker, "--resume"));
    let work = settings(&worker);
    let rules = work["permissions"]["deny"].as_array().unwrap();
    for rule in [
        "command(git commit*)",
        "command(git push*)",
        "command(git tag*)",
        "command(git merge*)",
        "command(git -C * push*)",
        "command(gh pr *)",
        "write_file(.git)",
        "write_file(.git/)",
        "write_file(.git/*)",
        "write_file(.git/**)",
        "mcp(*)",
        "execute_url(*)",
    ] {
        assert!(rules.iter().any(|v| v == rule));
    }
    let ask = build_agy_settings("worker", "ask");
    let rules = ask["permissions"]["deny"].as_array().unwrap();
    for rule in ["write_file(*)", "command(*)"] {
        assert!(rules.iter().any(|v| v == rule));
    }
    assert!(command("reviewer", "--bad", "low", None).is_err());
    assert!(command(
        "reviewer",
        "gemini",
        "low",
        Some("--dangerously-skip-permissions")
    )
    .is_err());
    assert!(command("worker", "gemini", "ultra-invalid", None).is_err());
    assert!(build_agy_stdin_message("bad\0prompt").is_err());
}
