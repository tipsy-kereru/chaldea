use super::stream::{events, is_alias, validate_cli_token, ParsedTurn};
use anyhow::Result;
use regex::Regex;
use std::{path::Path, sync::LazyLock};

static DENIED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)sandbox denied|permission denied|approval required|operation not permitted|read-only file system").unwrap()
});

pub fn build_codex_command(
    binary: &str,
    worktree: &Path,
    role: &str,
    model: &str,
    resume_session_id: Option<&str>,
    effort: &str,
) -> Result<Vec<String>> {
    let sandbox = if role == "reviewer" {
        "read-only"
    } else {
        "workspace-write"
    };
    let sid = resume_session_id.filter(|s| !s.is_empty());
    if !is_alias(model) {
        validate_cli_token(model, "model")?;
    }
    let mut cmd = vec![binary.into(), "exec".into()];
    if let Some(id) = sid {
        validate_cli_token(id, "session_id")?;
        cmd.extend([
            "resume".into(),
            "--json".into(),
            "-c".into(),
            format!("sandbox_mode=\"{sandbox}\""),
        ]);
    } else {
        cmd.extend([
            "--json".into(),
            "-C".into(),
            worktree.display().to_string(),
            "-s".into(),
            sandbox.into(),
        ]);
    }
    cmd.extend(["-c".into(), "approval_policy=\"never\"".into()]);
    if matches!(effort, "low" | "medium" | "high") {
        cmd.extend(["-c".into(), format!("model_reasoning_effort=\"{effort}\"")]);
    }
    if !is_alias(model) {
        cmd.extend(["-m".into(), model.into()]);
    }
    if let Some(id) = sid {
        cmd.push(id.into());
    }
    cmd.push("-".into());
    Ok(cmd)
}

pub fn parse_codex_jsonl(stdout: &str, stderr: &str, exit_code: i64) -> ParsedTurn {
    let mut turn = ParsedTurn::default();
    for obj in events(stdout) {
        turn.session(&obj["thread_id"]);
        match obj["type"].as_str() {
            Some("turn.completed") => turn.tokens(&obj["usage"]),
            Some(kind @ ("error" | "turn.failed")) => {
                let error = if kind == "error" { &obj } else { &obj["error"] };
                let message = error["message"].as_str().filter(|s| !s.trim().is_empty());
                turn.errors.push(message.unwrap_or(kind).into());
            }
            Some("item.completed" | "message.completed") => {
                let item = if obj["item"].is_object() {
                    &obj["item"]
                } else {
                    &obj
                };
                if item["type"] == "error" {
                    turn.errors
                        .push(item["message"].as_str().unwrap_or("error").into());
                    continue;
                }
                // Older JSONL streams omit the nested item type.
                if !matches!(
                    item["type"].as_str(),
                    None | Some("agent_message" | "message" | "message.completed")
                ) || (!item["role"].is_null() && item["role"] != "assistant")
                    || item["phase"] == "commentary"
                {
                    continue;
                }
                if let Some(text) = item["text"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    turn.text = text.into();
                } else if let Some(parts) = item["content"].as_array() {
                    let blocks: Vec<_> = parts
                        .iter()
                        .filter(|p| {
                            matches!(p["type"].as_str(), None | Some("text" | "output_text"))
                        })
                        .filter_map(|p| p["text"].as_str())
                        .filter(|text| !text.trim().is_empty())
                        .collect();
                    if !blocks.is_empty() {
                        turn.text = blocks.join("\n").trim().into();
                    }
                }
            }
            _ => {}
        }
    }
    if exit_code != 0 || !turn.errors.is_empty() {
        turn.permission_denied =
            DENIED.is_match(stderr) || turn.errors.iter().any(|msg| DENIED.is_match(msg));
    }
    turn.finish(exit_code, stderr)
}
