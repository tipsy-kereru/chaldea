use super::stream::{events, is_alias, validate_cli_token, ParsedTurn};
use anyhow::Result;
use serde_json::Value;

pub fn build_claude_command(
    binary: &str,
    role: &str,
    model: &str,
    approval: &str,
    remaining_budget_usd: Option<f64>,
    resume_session_id: Option<&str>,
    _allowed_paths: &[String],
) -> Result<Vec<String>> {
    let mut cmd = Vec::from(
        [
            binary,
            "-p",
            "--output-format",
            "stream-json",
            "--verbose",
            "--permission-prompts",
            "none",
        ]
        .map(String::from),
    );
    if !is_alias(model) {
        validate_cli_token(model, "model")?;
        cmd.extend(["--model".into(), model.into()]);
    }
    if let Some(budget) = remaining_budget_usd.filter(|&x| x > 0.0) {
        cmd.extend(["--max-budget-usd".into(), format!("{budget:.4}")]);
    }
    if let Some(sid) = resume_session_id.filter(|s| !s.is_empty()) {
        validate_cli_token(sid, "session_id")?;
        cmd.extend(["--resume".into(), sid.into()]);
    }
    if role == "reviewer" {
        cmd.extend(
            [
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
            ]
            .map(String::from),
        );
    } else {
        let mode = if approval == "auto" {
            "acceptEdits"
        } else {
            "dontAsk"
        };
        cmd.extend(
            [
                "--permission-mode",
                mode,
                "--disallowedTools",
                "Bash(git push)",
                "Bash(git push *)",
                "Bash(git -C * push*)",
                "Bash(git merge *)",
                "Bash(git commit *)",
                "Bash(gh pr create *)",
                "Bash(gh pr merge *)",
                "PowerShell(git push*)",
                "PowerShell(git merge*)",
                "PowerShell(git commit*)",
                "PowerShell(gh pr *)",
            ]
            .map(String::from),
        );
    }
    Ok(cmd)
}

fn record_error(turn: &mut ParsedTurn, error: &Value) {
    turn.is_error = true;
    for field in [error, &error["type"], &error["code"], &error["message"]] {
        if let Some(text) = field.as_str() {
            turn.errors.push(text.into());
        } else if field == 429 {
            turn.errors.push("429".into());
        }
    }
}

pub fn parse_claude_stream_json(stdout: &str, stderr: &str, exit_code: i64) -> ParsedTurn {
    let mut turn = ParsedTurn::default();
    for mut obj in events(stdout) {
        turn.session(&obj["session_id"]);
        turn.cost(&obj["total_cost_usd"]);
        turn.is_error |= obj["is_error"] == true;
        if obj["type"] == "error" {
            record_error(&mut turn, &obj);
        }
        if matches!(obj["type"].as_str(), Some("assistant" | "result" | "error"))
            && !obj["error"].is_null()
        {
            record_error(&mut turn, &obj["error"]);
        }
        if let Some(denials) = obj
            .get_mut("permission_denials")
            .and_then(Value::as_array_mut)
        {
            turn.permission_denials
                .extend(denials.drain(..).filter(Value::is_object));
        }
        if obj["type"] == "result" {
            turn.tokens(&obj["usage"]);
            if obj["subtype"]
                .as_str()
                .is_some_and(|s| s.starts_with("error"))
            {
                record_error(&mut turn, &obj["subtype"]);
            }
            if let Some(errors) = obj["errors"].as_array() {
                for error in errors {
                    record_error(&mut turn, error);
                }
            }
            if let Some(text) = obj["result"].as_str() {
                turn.saw_result = true;
                turn.text = text.trim().into();
            }
        } else if !turn.saw_result && obj["type"] == "assistant" {
            if let Some(content) = obj["message"]["content"].as_array() {
                let blocks: Vec<_> = content
                    .iter()
                    .filter(|part| part["type"] == "text")
                    .filter_map(|part| part["text"].as_str())
                    .collect();
                if !blocks.is_empty() {
                    turn.text = blocks.join("\n").trim().into();
                }
            }
        }
    }
    turn.finish(exit_code, stderr)
}
