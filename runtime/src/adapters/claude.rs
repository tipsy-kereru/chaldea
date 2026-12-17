use super::stream::{events, is_alias, validate_cli_token, ParsedTurn};
use super::{Event, Tool};
use anyhow::{ensure, Result};
use serde_json::Value;

// CLI rules are gitignore patterns. Never interpolate rule separators or negation.
pub(super) fn check_pattern(path: &str) -> Result<()> {
    ensure!(
        path.chars()
            .all(|c| c.is_alphanumeric() || "._-/*".contains(c))
            && !(path.contains('*') && path.ends_with('/')),
        "Claude cannot represent this allowed path; use literal components, * or **"
    );
    Ok(())
}

pub fn build_claude_command(
    binary: &str,
    role: &str,
    model: &str,
    approval: &str,
    remaining_budget_usd: Option<f64>,
    resume_session_id: Option<&str>,
    allowed_paths: &[String],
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
    ensure!(matches!(role, "worker" | "reviewer"), "Invalid Claude role");
    let writable = super::Harness::Claude.writable(role, approval, allowed_paths);
    cmd.extend(
        [
            "--restricted",
            "--strict-mcp-config",
            "--tools",
            if writable {
                "Read,Glob,Grep,Edit,Write"
            } else {
                "Read,Glob,Grep"
            },
            "--permission-mode",
            if writable { "dontAsk" } else { "plan" },
            "--disallowedTools",
            "NotebookEdit",
            "Bash",
            "PowerShell",
            "WebFetch",
            "WebSearch",
            "Agent",
        ]
        .map(String::from),
    );
    if writable {
        let mut rules = Vec::with_capacity(allowed_paths.len());
        for raw in allowed_paths {
            ensure!(
                crate::disk_gate::valid_allowed_path(raw),
                "Invalid write scope"
            );
            let normalized = raw.replace('\\', "/");
            let path = normalized.trim_start_matches("./");
            check_pattern(path)?;
            // **/* covers every file below the prefix, including nested directories.
            let path = path
                .strip_suffix("/*")
                .filter(|prefix| *prefix == "**" || prefix.ends_with("/**"))
                .unwrap_or(path);
            // Gitignore matches descendants of a wildcard-matched directory too;
            // D025 does not unless the pattern ends in a recursive wildcard.
            if path.contains('*') && path != "**" && !path.ends_with("/**") {
                cmd.push(format!("Edit(/{path}/**)"));
            }
            let suffix = if path.ends_with('/') { "**" } else { "" };
            rules.push(format!("Edit(/{path}{suffix})"));
        }
        cmd.push("--allowedTools".into());
        cmd.extend(rules);
    } else {
        cmd.extend(["Edit".into(), "Write".into()]);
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
        match obj["type"].as_str() {
            Some("system") if obj["subtype"] == "compact_boundary" => {
                turn.log.push(Event::ContextCompacted);
            }
            Some(role @ ("assistant" | "user")) => {
                if role == "assistant" && obj["message"].is_object() {
                    turn.log.push(Event::ModelResponded);
                }
                for block in obj["message"]["content"].as_array().into_iter().flatten() {
                    match (role, block["type"].as_str()) {
                        ("assistant", Some("tool_use")) => {
                            if let Some(name) = block["name"].as_str() {
                                turn.log.push(Event::ToolRequested(Tool::classify(name)));
                            }
                        }
                        ("user", Some("tool_result")) if block["tool_use_id"].is_string() => {
                            // Result blocks identify a call, not its tool name.
                            turn.log.push(if block["is_error"] == true {
                                Event::ToolFailed(Tool::Other)
                            } else {
                                Event::ToolCompleted(Tool::Other)
                            });
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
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
