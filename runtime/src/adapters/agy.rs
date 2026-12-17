use super::stream::{events, is_alias, limit, permission_target, validate_cli_token, ParsedTurn};
use super::{Event, EventLog, Tool};
use anyhow::{ensure, Result};
use regex::Regex;
use serde_json::{json, Value};
use std::{collections::HashMap, sync::LazyLock};

// A test tool reporting an ordinary OS PermissionError is not an agy policy denial.
static DENIED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)permission check failed|permission denied for |matches user-configured deny rule",
    )
    .unwrap()
});

pub fn build_agy_settings(role: &str, approval: &str) -> Value {
    let mut deny = Vec::new();
    if role == "reviewer" || approval != "auto" {
        deny.extend(["write_file(*)", "command(*)"]);
    }
    if role == "reviewer" {
        deny.extend(["mcp(*)", "read_url(*)", "execute_url(*)"]);
    } else {
        deny.extend([
            "command(git commit*)",
            "command(git push*)",
            "command(git tag*)",
            "command(git merge*)",
            "command(git -C * commit*)",
            "command(git -C * push*)",
            "command(git -C * tag*)",
            "command(git -C * merge*)",
            "command(gh pr *)",
            "write_file(.git)",
            "write_file(.git/)",
            "write_file(.git/*)",
            "write_file(.git/**)",
            "mcp(*)",
            "execute_url(*)",
        ]);
    }
    json!({"enableTerminalSandbox": true, "permissions": {"deny": deny}})
}

pub fn build_agy_command(
    binary: &str,
    role: &str,
    model: &str,
    effort: &str,
    approval: &str,
    resume_session_id: Option<&str>,
    print_timeout_seconds: f64,
) -> Result<Vec<String>> {
    let secs = print_timeout_seconds.round_ties_even().max(1.0) as u64;
    let mut cmd = Vec::from(
        [
            binary,
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--disable-slash-commands",
            "--sandbox",
            "--settings",
        ]
        .map(String::from),
    );
    cmd.extend([
        build_agy_settings(role, approval).to_string(),
        "--print-timeout".into(),
        format!("{secs}s"),
    ]);
    if !is_alias(model) {
        validate_cli_token(model, "model")?;
        cmd.extend(["--model".into(), model.into()]);
    }
    if !is_alias(effort) {
        ensure!(
            matches!(effort, "none" | "low" | "medium" | "high" | "xhigh" | "max"),
            "Unsupported agy effort value rejected: {effort:?}"
        );
        cmd.extend(["--effort".into(), effort.into()]);
    }
    if role != "reviewer" && approval == "auto" {
        cmd.extend(["--mode".into(), "auto".into()]);
    }
    if let Some(sid) = resume_session_id.filter(|s| !s.is_empty()) {
        validate_cli_token(sid, "session_id")?;
        cmd.extend(["--resume".into(), sid.into()]);
    }
    Ok(cmd)
}

pub fn build_agy_stdin_message(prompt: &str) -> Result<String> {
    ensure!(!prompt.contains('\0'), "NUL byte rejected in prompt");
    Ok(format!(
        "{{\"event\": \"user\", \"message\": {{\"content\": {}}}}}\n",
        serde_json::to_string(prompt)?
    ))
}

fn error_message(value: &Value) -> Option<&str> {
    [value, &value["message"], &value["error"]]
        .into_iter()
        .filter_map(Value::as_str)
        .find(|s| !s.is_empty())
}

fn record_error(turn: &mut ParsedTurn, source: &str, msg: &str) {
    turn.is_error = true;
    if !msg.is_empty() {
        turn.errors.push(msg.into());
        if DENIED.is_match(msg) {
            turn.permission_denials
                .push(json!({"tool_name": source, "target": "", "reason": limit(msg, 300)}));
        }
    }
}

pub fn parse_agy_stream_json(stdout: &str, stderr: &str, exit_code: i64) -> ParsedTurn {
    let mut turn = ParsedTurn::default();
    let mut steps = HashMap::<i64, String>::new();
    let mut last_step = None;
    let mut final_text = None;
    let mut observed = std::collections::HashSet::new();
    let mut last_overflow = None;
    let mut fresh = |step: &Value, event: Event| {
        let Some(index) = step["step_index"].as_i64() else {
            return true;
        };
        let key = (index, event);
        if observed.len() < EventLog::LIMIT {
            observed.insert(key)
        } else {
            // Keep recognizing retained steps and the currently streaming overflow step.
            !observed.contains(&key) && last_overflow.replace(key) != Some(key)
        }
    };
    for obj in events(stdout) {
        turn.session(&obj["conversation_id"]);
        match obj["event"].as_str() {
            Some("error") => {
                let msg = error_message(&obj["error"])
                    .or_else(|| obj["message"].as_str())
                    .unwrap_or_default();
                record_error(&mut turn, "agy_event_error", msg);
            }
            Some("step_update") => {
                let step = &obj["step_update"];
                turn.session(&step["conversation_id"]);
                // Deduplicate snapshot observations, not text deltas or later denials.
                if step["step_type"] == "agent_response" {
                    if step["state"] == "DONE" && fresh(step, Event::ModelResponded) {
                        turn.log.push(Event::ModelResponded);
                    }
                    turn.is_error |= step["state"] == "ERROR";
                    if let (Some(idx), Some(delta)) =
                        (step["step_index"].as_i64(), step["text_delta"].as_str())
                    {
                        steps.entry(idx).or_default().push_str(delta);
                        last_step = Some(idx);
                    }
                } else if step["step_type"] == "tool" {
                    let info = &step["tool_info"];
                    let name = [&step["tool_name"], &info["name"]]
                        .into_iter()
                        .filter_map(Value::as_str)
                        .find(|s| !s.is_empty())
                        .unwrap_or("tool_access");
                    let tool = Tool::classify(name);
                    let denial = if step["state"] == "ERROR" {
                        error_message(&info["error"]).filter(|msg| DENIED.is_match(msg))
                    } else {
                        None
                    };
                    let event = match step["state"].as_str() {
                        Some("RUNNING") => Event::ToolRequested(tool),
                        Some("DONE") => Event::ToolCompleted(tool),
                        Some("ERROR") if denial.is_some() => Event::ToolDenied(tool),
                        Some("ERROR") => Event::ToolFailed(tool),
                        _ => continue,
                    };
                    if !fresh(step, event) {
                        continue;
                    }
                    let Some(msg) = denial else {
                        turn.log.push(event);
                        continue;
                    };
                    let params = &info["parameters"];
                    let target = if params.is_object() {
                        permission_target(params)
                    } else {
                        String::new()
                    };
                    turn.permission_denials.push(
                        json!({"tool_name": name, "target": target, "reason": limit(msg, 300)}),
                    );
                }
            }
            Some("result") => {
                let result = &obj["result"];
                turn.saw_result |= result.is_object();
                turn.session(&result["conversation_id"]);
                let status = result["status"].as_str().unwrap_or("None");
                if !status.eq_ignore_ascii_case("SUCCESS") {
                    turn.is_error = true;
                    turn.errors.push(format!("agy result status={status}"));
                }
                if let Some(text) = result["response"].as_str() {
                    final_text = Some(text.trim().to_owned());
                }
                let msg = error_message(&result["error"]).unwrap_or_default().trim();
                if result["error"].is_object() || !msg.is_empty() {
                    record_error(&mut turn, "agy_result_error", msg);
                }
                turn.tokens(&result["usage"]);
                turn.cost(&result["usage"]["cost_usd"]);
            }
            _ => {}
        }
    }
    if !turn.saw_result {
        turn.is_error = true;
        turn.errors
            .push("agy stream-json output missing terminal result event".into());
    }
    turn.text = final_text
        .or_else(|| last_step.map(|idx| steps[&idx].trim().to_owned()))
        .unwrap_or_default();
    turn.finish(exit_code, stderr)
}
