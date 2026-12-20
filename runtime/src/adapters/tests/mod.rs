use super::*;
use std::fs;
use tempfile::tempdir;

mod commands;
mod process;
mod properties;
mod streams;

#[test]
fn policy_tiers_fallback_approval_and_malformed_rows() {
    let root = tempdir().unwrap();
    let path = root.path().join("AGENTS.md");
    let policy = "# Project\n\
        <!-- chaldea-harness:start -->\n\
        ## Chaldea harness policy\n\
        - coordinator: codex · gpt-5 · high\n\
        - worker light: claude · haiku · low\n\
        - worker standard: claude · sonnet · medium\n\
        - worker hard: claude · opus · high\n\
        - reviewer: codex · gpt-5 · high\n\
        - worker fallback: omp · anthropic/claude-sonnet · high\n\
        - approval: auto\n\
        <!-- chaldea-harness:end -->\n";
    fs::write(&path, policy).unwrap();
    let parsed = parse_harness_policy(&path, "standard").unwrap();
    assert_eq!(parsed.coordinator.harness, "codex");
    assert_eq!(parsed.worker.harness, "claude");
    assert_eq!(parsed.worker.model, "sonnet");
    assert_eq!(parsed.worker.effort, "medium");
    assert_eq!(parsed.reviewer.harness, "codex");
    assert_eq!(
        parsed.worker_fallback.unwrap().model,
        "anthropic/claude-sonnet"
    );
    assert_eq!(parsed.approval, "auto");
    assert_eq!(
        parse_harness_policy(&path, "light").unwrap().worker.model,
        "haiku"
    );
    assert_eq!(
        parse_harness_policy(&path, "hard").unwrap().worker.model,
        "opus"
    );
    assert!(parse_harness_policy(&path, "other")
        .unwrap_err()
        .is::<PolicyParseError>());
    fs::write(
        &path,
        policy.replace(
            "- approval: auto",
            "- reviewer fallback: claude · sonnet · high",
        ),
    )
    .unwrap();
    let old = parse_harness_policy(&path, "standard").unwrap();
    assert_eq!(old.approval, "ask");
    assert_eq!(old.reviewer_fallback.unwrap().model, "sonnet");
    for bad in [
        policy.repeat(2),
        String::new(),
        "<!-- chaldea-harness:end --><!-- chaldea-harness:start -->".into(),
        policy.replace("- approval: auto", "- approval: auto\n- approval: ask"),
        policy.replace("- approval: auto", "- approval: yes"),
        policy.replace("- approval: auto", "- reviewer: codex · gpt-5 · low"),
        policy.replace("- approval: auto", "- unknown: codex · gpt-5 · low"),
        policy.replace("- approval: auto", "unexpected"),
        policy.replace("- approval: auto", "- no colon"),
        policy.replace("- worker light: claude · haiku · low", ""),
        policy.replace(" · haiku · ", " ·  · "),
        policy.replace(" · ", "·"),
    ] {
        fs::write(&path, &bad).unwrap();
        assert!(
            parse_harness_policy(&path, "standard")
                .unwrap_err()
                .is::<PolicyParseError>(),
            "{bad}"
        );
    }
}

fn output(code: i64, text: &str) -> Captured {
    Captured {
        code,
        stdout: text.into(),
        stderr: String::new(),
    }
}

fn probe(
    kind: Harness,
    role: &str,
    auth: bool,
    mut run: impl FnMut(&[&str]) -> Result<Captured>,
) -> PreflightResult {
    let root = tempdir().unwrap();
    let binary = std::env::current_exe().unwrap();
    preflight::probe(
        kind,
        role,
        role == "worker",
        root.path(),
        binary.to_str(),
        auth,
        |_, args, cwd| {
            assert_eq!(cwd, root.path());
            run(args)
        },
    )
}

#[test]
fn workers_validate_scopes_before_approval_reduces_permissions() {
    let root = tempdir().unwrap();
    for kind in [Harness::Claude, Harness::Agy] {
        for scope in ["../outside", ".git/config", "src/../x", "C:\\file"] {
            assert!(kind
                .write_policy("worker", "ask", root.path(), &[scope.into()])
                .is_err());
        }
        assert_eq!(
            kind.write_policy("worker", "ask", root.path(), &["calc.rs".into()])
                .unwrap(),
            WritePolicy::ReadOnly
        );
    }
}

#[test]
fn claude_preflight_requires_success_and_reviewer_lockdown() {
    const HELP: &str = "--print --output-format --permission-mode --permission-prompts --disallowedTools --max-budget-usd --resume --verbose";
    assert!(
        !probe(Harness::Claude, "worker", false, |_| anyhow::bail!(
            "exec failed"
        ))
        .ok
    );
    assert!(!probe(Harness::Claude, "worker", false, |_| Ok(output(1, HELP))).ok);
    assert!(!probe(Harness::Claude, "worker", false, |_| Ok(output(0, HELP))).ok);
    let full = format!("{HELP} --restricted --strict-mcp-config --tools --allowedTools dontAsk");
    assert!(probe(Harness::Claude, "worker", false, |_| Ok(output(0, &full))).ok);
    let similar = full.replace("--allowedTools", "--allowedTools-extra");
    assert!(
        !probe(Harness::Claude, "worker", false, |_| Ok(output(
            0, &similar
        )))
        .ok
    );
    assert!(!probe(Harness::Claude, "reviewer", false, |_| Ok(output(0, HELP))).ok);
    assert!(
        probe(Harness::Claude, "reviewer", true, |args| match args {
            ["--help"] => Ok(Captured {
                stderr: "--restricted --strict-mcp-config --tools".into(),
                ..output(0, HELP)
            }),
            ["auth", "status"] => Ok(output(0, "")),
            _ => panic!("unexpected probe {args:?}"),
        })
        .ok
    );
}

#[test]
fn codex_preflight_requires_read_only_resume_and_config() {
    const HELP: &str = "--json --sandbox read-only workspace-write --cd resume";
    assert!(
        probe(Harness::Codex, "reviewer", true, |args| match args {
            ["exec", "--help"] => Ok(output(0, HELP)),
            ["exec", "resume", "--help"] => Ok(output(0, "--json --config")),
            ["login", "status"] => Ok(output(0, "")),
            _ => panic!("unexpected probe {args:?}"),
        })
        .ok
    );
    assert!(
        !probe(Harness::Codex, "reviewer", false, |_| Ok(output(
            0,
            &HELP.replace("read-only", "")
        )))
        .ok
    );
    for code in [0, 2] {
        assert!(
            !probe(Harness::Codex, "worker", false, |args| {
                Ok(if args.contains(&"resume") {
                    output(code, "--json")
                } else {
                    output(0, HELP)
                })
            })
            .ok
        );
    }
}

#[test]
fn agy_preflight_checks_help_and_optional_login_status() {
    const HELP: &str = "--input-format --output-format --mode --model --effort --resume --sandbox --settings --disable-slash-commands --print-timeout";
    assert!(
        !probe(Harness::Agy, "worker", false, |_| anyhow::bail!(
            "exec failed"
        ))
        .ok
    );
    assert!(
        !probe(Harness::Agy, "reviewer", false, |_| Ok(output(
            0,
            "--print --model"
        )))
        .ok
    );
    assert!(!probe(Harness::Agy, "worker", false, |_| Ok(output(1, HELP))).ok);
    for (role, auth, code, expected) in [
        ("reviewer", false, 1, true),
        ("reviewer", true, 1, false),
        ("worker", true, 0, true),
    ] {
        let mut queried = false;
        let result = probe(Harness::Agy, role, auth, |args| match args {
            ["--help"] => Ok(output(0, HELP)),
            ["login", "--status"] => {
                queried = true;
                Ok(output(code, ""))
            }
            _ => panic!("unexpected probe {args:?}"),
        });
        assert_eq!(queried, auth);
        assert_eq!(result.ok, expected);
        assert_eq!(result.supports_unattended, expected);
    }
}
