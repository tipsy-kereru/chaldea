use super::TurnRequest;
use crate::store::validate_state_dir;
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::path::Path;
use uuid::Uuid;

pub(crate) fn validate_binding(model: &str, effort: &str) -> Result<()> {
    let component = |s: &str| {
        s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    };
    ensure!(
        model.len() <= 200 && model.contains('/') && model.split('/').all(component),
        "OMP requires an exact provider/model binding"
    );
    ensure!(
        matches!(
            effort,
            "off" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
        ),
        "Unsupported OMP thinking level"
    );
    Ok(())
}

pub(super) fn command(
    binary: &str,
    req: TurnRequest<'_>,
    approval: &str,
    timeout: f64,
    session: &str,
    state: &Path,
) -> Result<Vec<String>> {
    validate_binding(req.model, req.effort)?;
    ensure!(
        approval == "auto",
        "Unattended OMP requires explicit auto approval"
    );
    ensure!(
        Uuid::parse_str(session)?.to_string() == session,
        "Invalid OMP session identity"
    );
    ensure!(
        matches!(req.role, "worker" | "reviewer"),
        "Unsupported OMP role"
    );
    let tools = if super::Harness::Omp.writable(req.role, approval, &req.task.allowed_paths) {
        "read,grep,glob,edit,write"
    } else {
        "read,grep,glob"
    };
    let key = Sha256::digest(req.run.run_id.as_bytes());
    let path = state.join(format!("omp-{key:x}-{}-{}", req.task.task_id, req.role));
    let dir = validate_state_dir(
        &path,
        &[
            Path::new(&req.run.repo_root),
            Path::new(&req.run.worktree_path),
        ],
    )?;
    std::fs::create_dir_all(&dir)?;
    let mut args = vec![
        binary.into(),
        "--print".into(),
        "--mode=json".into(),
        "--no-tools".into(),
        format!("--tools={tools}"),
        "--no-extensions".into(),
        "--no-skills".into(),
        "--no-rules".into(),
        "--no-context-files".into(),
        "--no-title".into(),
        "--offline".into(),
        "--no-lsp".into(),
        "--no-pty".into(),
        "--no-prewalk".into(),
        "--approval-mode=yolo".into(),
        format!("--model={}", req.model),
        format!("--thinking={}", req.effort),
        format!("--max-time={}s", timeout.ceil().max(1.0)),
        format!(
            "--session-dir={}",
            dir.to_str().context("Invalid session directory")?
        ),
        if req.resume_session_id.is_some() {
            format!("--resume={session}")
        } else {
            format!("--session-id={session}")
        },
    ];
    if req.run.budget_max_usd > 0.0 {
        args.push(format!(
            "--max-cost={}",
            req.run.budget_max_usd - req.run.cost_usd
        ));
    }
    Ok(args)
}

#[test]
fn exact_model_and_bounded_effort_only() {
    assert!(validate_binding("openai-codex/gpt-5.4", "high").is_ok());
    for (model, effort) in [
        ("fuzzy", "low"),
        ("a/../b", "low"),
        ("a/b --tools=bash", "low"),
        ("a/b", "persistent"),
    ] {
        assert!(validate_binding(model, effort).is_err());
    }
}
