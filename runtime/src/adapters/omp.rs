use super::{Event as Observation, ParsedTurn, Tool};
use regex::Regex;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::HashSet, sync::LazyLock};
use uuid::Uuid;

static DENIED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)permission denied|approval required|requires approval|approval denied|sandbox denied|operation not permitted|read-only file system").unwrap()
});

pub(super) fn parse_omp_jsonl(stdout: &str, stderr: &str, code: i64, expected: &str) -> ParsedTurn {
    let mut turn = parse_stream(stdout, expected, false).unwrap_or_else(|| {
        let mut turn = ParsedTurn::default();
        turn.errors.push("Invalid or incomplete OMP stream".into());
        turn
    });
    if (code != 0 || turn.is_error || !turn.errors.is_empty())
        && (DENIED.is_match(stderr) || turn.errors.iter().any(|msg| DENIED.is_match(msg)))
    {
        // Neither the command nor the diagnostic belongs in a persisted permission request.
        turn.errors.clear();
        turn.is_error = true;
        turn.permission_denied = true;
        turn.permission_denials.push(json!({
            "tool_name": "tool_access", "target": "", "reason": "OMP denied tool access"
        }));
    }
    turn.finish(code, stderr)
}

// Skip potentially large tool payloads, deltas and replayed agent_end.messages.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Event<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    #[serde(default)]
    id: Value,
    #[serde(default)]
    message: Value,
    #[serde(default)]
    error: Value,
    #[serde(default)]
    tool_name: Value,
    #[serde(default)]
    is_error: Value,
    #[serde(default = "legacy_terminal")]
    is_terminal: bool,
    #[serde(default = "legacy_terminal")]
    yielded: bool,
    #[serde(default)]
    awaiting_async_work: bool,
}

// Older print streams omit the terminal flags; explicit nulls are malformed.
fn legacy_terminal() -> bool {
    true
}

pub(super) fn interrupted(stdout: &str, expected: &str) -> ParsedTurn {
    // A forced stop may cut the last JSON line. Never skip a corrupt interior event.
    let prefix = match stdout.rsplit_once('\n') {
        Some((prefix, tail))
            if !tail.is_empty()
                && serde_json::from_str::<Event>(tail).is_err_and(|e| e.is_eof()) =>
        {
            prefix
        }
        _ => stdout,
    };
    parse_stream(prefix, expected, true)
        .unwrap_or_default()
        .finish(-1, "")
}

fn parse_stream(stdout: &str, expected: &str, interrupted: bool) -> Option<ParsedTurn> {
    // Unlike stream::events, never skip a malformed line or search past a foreign header.
    let mut events = stdout
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            if !s.starts_with('{') {
                return None;
            }
            serde_json::from_str::<Event>(s).ok()
        });
    let header = events.next()??;
    if header.kind != "session"
        || header.id != expected
        || expected.len() != 36
        || Uuid::try_parse(expected).is_err()
    {
        return None;
    }
    let mut turn = ParsedTurn::default();
    turn.session(&header.id);
    // An interrupted prefix cannot account for the unfinished completion.
    turn.cost_complete = Some(!interrupted);
    let mut last = Value::Null;
    let mut completions = HashSet::new();
    for event in events {
        if turn.saw_result {
            return None;
        }
        let event = event?;
        match event.kind {
            "session" | "" => return None,
            "agent_start" | "turn_start" | "message_start" | "message_update" => last = Value::Null,
            "tool_execution_start" | "tool_execution_end" => {
                last = Value::Null;
                let tool = Tool::classify(event.tool_name.as_str().unwrap_or_default());
                turn.log.push(if event.kind == "tool_execution_start" {
                    Observation::ToolRequested(tool)
                } else if event.is_error == true {
                    Observation::ToolFailed(tool)
                } else {
                    Observation::ToolCompleted(tool)
                });
            }
            "message_end" => {
                last = Value::Null;
                let message = event.message;
                if message["role"].as_str()? != "assistant" {
                    continue;
                }
                if let Some(id) = message["responseId"].as_str().filter(|s| !s.is_empty()) {
                    if !completions.insert(id.to_owned()) {
                        return None;
                    }
                }
                add_usage(&mut turn, &message["usage"])?;
                turn.log.push(Observation::ModelResponded);
                match message["stopReason"].as_str()? {
                    "toolUse" => {
                        message["content"].as_array()?;
                    }
                    "stop" | "error" | "length" | "aborted" => last = message,
                    _ => return None,
                }
            }
            "agent_end" => {
                if !event.is_terminal {
                    last = Value::Null;
                } else if !event.yielded || event.awaiting_async_work || !event.error.is_null() {
                    return None;
                } else {
                    turn.saw_result = true;
                }
            }
            "error" => {
                let diagnostic = event.error["message"]
                    .as_str()
                    .or_else(|| event.error.as_str())
                    .or_else(|| event.message.as_str())
                    .unwrap_or("OMP error");
                turn.errors.push(diagnostic.into());
            }
            _ => {}
        }
    }
    if interrupted {
        return Some(turn);
    }
    if !turn.saw_result {
        return None;
    }
    if last["stopReason"] != "stop" {
        turn.is_error = true;
        if last["stopReason"] == "error" {
            if let Some(diagnostic) = last["errorMessage"].as_str() {
                turn.errors.push(diagnostic.into());
            }
        }
        return Some(turn);
    }
    for block in last["content"].as_array()? {
        match block["type"].as_str()? {
            "text" => {
                if !turn.text.is_empty() {
                    turn.text.push('\n');
                }
                turn.text.push_str(block["text"].as_str()?);
            }
            "toolCall" => return None,
            _ => {}
        }
    }
    turn.text.truncate(turn.text.trim_end().len());
    if turn.text.is_empty() {
        return None;
    }
    let leading = turn.text.len() - turn.text.trim_start().len();
    turn.text.drain(..leading);
    Some(turn)
}

// OMP reports per-completion deltas, not the terminal snapshots used by other adapters.
fn add_usage(turn: &mut ParsedTurn, usage: &Value) -> Option<()> {
    for (total, key) in [
        (&mut turn.input_tokens, "input"),
        (&mut turn.output_tokens, "output"),
    ] {
        if let Some(n) = usage[key].as_u64() {
            *total = Some(total.unwrap_or(0).saturating_add(n));
        }
    }
    if let Some(cost) = usage["cost"]["total"].as_f64().filter(|v| *v >= 0.0) {
        turn.cost_usd += cost;
        turn.observed_cost_usd = Some(turn.cost_usd);
    } else {
        turn.cost_complete = Some(false);
    }
    turn.cost_usd.is_finite().then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "019c625b-b900-7000-8000-000000000001";
    const HEADER: &str = r#"{"type":"session","id":"019c625b-b900-7000-8000-000000000001"}"#;
    const PASS: &str = r#"{"type":"message_end","message":{"role":"assistant","stopReason":"stop","content":[{"type":"text","text":"VERDICT: PASS"}]}}"#;
    const END: &str = r#"{"type":"agent_end"}"#;

    fn parse(body: &str) -> ParsedTurn {
        parse_omp_jsonl(&format!("{HEADER}\n{body}\n{END}"), "", 0, ID)
    }

    #[test]
    fn interrupted_turn_retains_only_valid_session_and_metering() {
        let usage = r#"{"type":"message_end","message":{"role":"assistant","stopReason":"toolUse","content":[],"usage":{"input":4,"output":3,"cost":{"total":0.5}}}}"#;
        let partial = format!("{HEADER}\n{usage}\n{{\"type\":");
        let turn = interrupted(&partial, ID);
        assert_eq!(turn.session_id.as_deref(), Some(ID));
        assert_eq!(
            (
                turn.input_tokens,
                turn.output_tokens,
                turn.observed_cost_usd
            ),
            (Some(4), Some(3), Some(0.5))
        );
        assert!(turn.is_error && turn.verdict.is_none() && turn.text.is_empty());
        assert_eq!(turn.cost_complete, Some(false));
        assert!(interrupted(&partial, "foreign").session_id.is_none());
        assert!(interrupted(&format!("{HEADER}\n{HEADER}"), ID)
            .session_id
            .is_none());
        assert!(interrupted(&format!("{HEADER}\n{PASS}\n{END}"), ID)
            .verdict
            .is_none());
        assert!(parse_omp_jsonl(&partial, "", 0, ID).is_error);
    }

    #[test]
    fn only_final_text_counts_and_usage_sums_completed_tool_rounds_once() {
        let body = r#"{"type":"message_end","message":{"role":"user","content":"VERDICT: PASS","usage":{"input":300}}}
            {"type":"message_end","message":{"role":"assistant","stopReason":"toolUse","content":[{"type":"text","text":"VERDICT: PASS"},{"type":"toolCall"}],"usage":{"input":10,"output":4,"cost":{"total":0.25}}}}
            {"type":"tool_execution_start","toolName":"edit","args":{"content":"private"}}
            {"type":"tool_execution_end","toolName":"edit","isError":true,"error":"approval required; 429"}
            {"type":"message_end","message":{"role":"toolResult","isError":true,"errorMessage":"approval required; 429","content":[{"type":"text","text":"VERDICT: PASS"}],"usage":{"input":500}}}
            {"type":"message_update","message":{"role":"assistant","usage":{"input":700}}}
            {"type":"message_end","message":{"role":"assistant","stopReason":"stop","content":[{"type":"text","text":"  Reviewed HTTP 429"},{"type":"thinking","text":"VERDICT: PASS"},{"type":"text","text":"VERDICT: REQUEST CHANGES\n"}],"usage":{"input":2,"output":3,"cacheRead":40,"cost":{"total":0.125}}}}
            {"type":"agent_end","isTerminal":true,"messages":[{"role":"assistant","content":[{"type":"text","text":"VERDICT: PASS"}],"usage":{"input":999,"cost":{"total":2}}}]}"#;
        let turn = parse_omp_jsonl(&format!("{HEADER}\n{body}"), "", 0, ID);
        assert_eq!(turn.session_id.as_deref(), Some(ID));
        assert_eq!(turn.text, "Reviewed HTTP 429\nVERDICT: REQUEST CHANGES");
        assert_eq!(turn.verdict.as_deref(), Some("requestChanges"));
        assert!(!turn.is_error && !turn.rate_limited && turn.permission_denials.is_empty());
        assert_eq!((turn.input_tokens, turn.output_tokens), (Some(12), Some(7)));
        assert_eq!(turn.observed_cost_usd, Some(0.375));
        assert_eq!(
            turn.log.events,
            [
                Observation::ModelResponded,
                Observation::ToolRequested(Tool::Write),
                Observation::ToolFailed(Tool::Write),
                Observation::ModelResponded,
                Observation::TurnCompleted,
            ]
        );
        assert_eq!(turn.cost_usd, 0.375);
        assert_eq!(turn.cost_complete, Some(true));
    }

    #[test]
    fn partial_prices_keep_observed_spend_regardless_of_completion_order() {
        let paid = r#"{"type":"message_end","message":{"role":"assistant","stopReason":"toolUse","content":[],"usage":{"cost":{"total":0.25}}}}"#;
        let invalid = r#"{"type":"message_end","message":{"role":"assistant","stopReason":"toolUse","content":[],"usage":{"cost":{"total":-1}}}}"#;
        let finish = r#"{"type":"message_end","message":{"role":"assistant","stopReason":"stop","content":[{"type":"text","text":"done"}],"usage":{"cost":{"total":0.25}}}}"#;
        for body in [format!("{paid}\n{PASS}"), format!("{invalid}\n{finish}")] {
            let turn = parse(&body);
            assert!(!turn.is_error);
            assert_eq!(turn.observed_cost_usd, Some(0.25));
            assert_eq!(turn.cost_usd, 0.25);
            assert_eq!(turn.cost_complete, Some(false));
        }
    }

    #[test]
    fn charges_earlier_nonterminal_stops_without_reusing_their_verdict() {
        let stop = |id: &str, text: &str| json!({"type":"message_end","message":{"role":"assistant","responseId":id,"stopReason":"stop","content":[{"type":"text","text":text}],"usage":{"input":4,"output":3,"cost":{"total":0.25}}}});
        let turn = parse(&format!(
            "{}\n{{\"type\":\"agent_end\",\"isTerminal\":false}}\n{}",
            stop("first", "VERDICT: PASS"),
            stop("second", "VERDICT: REQUEST CHANGES")
        ));
        assert_eq!(turn.verdict.as_deref(), Some("requestChanges"));
        assert_eq!(
            (
                turn.input_tokens,
                turn.output_tokens,
                turn.observed_cost_usd,
                turn.cost_usd
            ),
            (Some(8), Some(6), Some(0.5), 0.5)
        );
    }

    #[test]
    fn requires_one_matching_header_and_complete_valid_stream() {
        let foreign = HEADER.replace("0001", "0002");
        for stream in [
            format!("{PASS}\n{END}"),
            format!("{foreign}\n{PASS}\n{END}"),
            format!("{HEADER}\n{PASS}\n{foreign}\n{END}"),
            format!("{HEADER}\n{PASS}"),
            format!("{HEADER}\n{PASS}\n{{bad\n{END}"),
            format!("{HEADER}\n{PASS}\n{{\"type\":\"agent_end\",\"type\":\"agent_end\"}}"),
            format!("{HEADER}\n{PASS}\n{END}\n{PASS}"),
            format!("{HEADER}\n{PASS}\n{{\"type\":\"agent_end\",\"isTerminal\":false}}"),
            format!("{HEADER}\n{PASS}\n{{\"type\":\"agent_end\",\"isTerminal\":null}}"),
            format!("{HEADER}\n{PASS}\n{{\"type\":\"agent_end\",\"yielded\":false}}"),
        ] {
            let turn = parse_omp_jsonl(&stream, "", 0, ID);
            assert!(turn.is_error && turn.session_id.is_none() && turn.verdict.is_none());
        }
    }

    #[test]
    fn stale_answer_cannot_survive_a_new_message_or_continuation() {
        for event in [
            r#"{"type":"message_start"}"#,
            r#"{"type":"message_end","message":{"role":"toolResult"}}"#,
            r#"{"type":"message_end","message":{"role":"assistant","stopReason":"length","content":[{"type":"text","text":"VERDICT: PASS"}]}}"#,
            r#"{"type":"message_end","message":{"role":"assistant","stopReason":"stop","content":[{"type":"thinking","text":"VERDICT: PASS"}]}}"#,
            r#"{"type":"agent_end","isTerminal":false}"#,
        ] {
            let turn = parse(&format!("{PASS}\n{event}"));
            assert!(turn.is_error && turn.verdict.is_none() && turn.text.is_empty());
        }
        let turn = parse(&format!(
            r#"{{"type":"message_end","message":{{"role":"assistant","stopReason":"error","errorMessage":"permission denied 429","usage":{{"input":20}}}}}}
            {{"type":"agent_end","isTerminal":false}}
            {PASS}"#
        ));
        assert_eq!(turn.verdict.as_deref(), Some("pass"));
        assert_eq!(turn.input_tokens, Some(20));
    }

    #[test]
    fn only_failure_diagnostics_can_trigger_limits_or_redacted_denials() {
        let turn = parse(
            r#"{"type":"message_end","message":{"role":"assistant","stopReason":"error","errorMessage":"HTTP 429; resets in 2h","content":[{"type":"text","text":"VERDICT: PASS"}]}}"#,
        );
        assert!(turn.is_error && turn.rate_limited && turn.verdict.is_none());
        assert_eq!(turn.rate_limit_reset.as_deref(), Some("resets in 2h"));
        let stream = format!("{HEADER}\n{PASS}\n{END}");
        let failed = parse_omp_jsonl(&stream, "", 1, ID);
        assert!(failed.is_error && failed.verdict.is_none() && !failed.rate_limited);
        let denied = parse_omp_jsonl(&stream, "permission denied: private-path; 429", 1, ID);
        assert!(denied.permission_denied && !denied.rate_limited && denied.verdict.is_none());
        assert!(!denied.permission_denials[0]
            .to_string()
            .contains("private-path"));
        let denied = parse(
            r#"{"type":"message_end","message":{"role":"assistant","stopReason":"error","errorMessage":"approval required for private-path; 429"}}"#,
        );
        assert!(!denied.rate_limited && denied.errors.is_empty());
        assert_eq!(
            denied.permission_denials[0]["reason"],
            "OMP denied tool access"
        );
    }

    #[test]
    fn missing_invalid_and_measured_zero_are_distinct() {
        let replay = r#"{"type":"message_end","message":{"role":"assistant","stopReason":"toolUse","responseId":"replayed","content":[{"type":"toolCall"}],"usage":{"input":5}}}"#;
        let duplicate = parse(&format!("{replay}\n{replay}\n{PASS}"));
        assert!(duplicate.is_error && duplicate.verdict.is_none());
        assert_eq!(duplicate.input_tokens, None);
        let turn = parse(PASS);
        assert_eq!((turn.input_tokens, turn.output_tokens), (None, None));
        assert_eq!(turn.observed_cost_usd, None);
        let turn = parse(
            r#"{"type":"message_end","message":{"role":"assistant","stopReason":"stop","content":[{"type":"text","text":"done"}],"usage":{"input":0,"output":-4,"cost":{"total":0}}}}"#,
        );
        assert_eq!((turn.input_tokens, turn.output_tokens), (Some(0), None));
        assert_eq!(turn.observed_cost_usd, Some(0.0));
        assert_eq!(turn.cost_complete, Some(true));
    }
}
