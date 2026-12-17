use super::super::{
    agy::parse_agy_stream_json, claude::parse_claude_stream_json, codex::parse_codex_jsonl,
    stream::normalize_verdict, Event, Tool,
};
use serde_json::json;

#[test]
fn observations_use_closed_classes_not_raw_content() {
    let claude = parse_claude_stream_json(
        r#"{"type":"system","subtype":"compact_boundary"}
        {"type":"assistant","message":{"content":[{"type":"tool_use","name":"Write","input":{"content":"private"}}]}}
        {"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"private","content":"private"}]}}
        {"type":"result","permission_denials":[{"tool_name":"private_extension","tool_input":{"path":"private"}}]}"#,
        "",
        0,
    );
    assert_eq!(
        claude.log.events,
        [
            Event::ContextCompacted,
            Event::ModelResponded,
            Event::ToolRequested(Tool::Write),
            Event::ToolCompleted(Tool::Other),
            Event::ToolDenied(Tool::Other),
            Event::TurnFailed,
        ]
    );
    assert!(!serde_json::to_string(&claude.log)
        .unwrap()
        .contains("private"));
    let codex = parse_codex_jsonl(
        r#"{"type":"item.started","item":{"type":"command_execution","command":"private"}}
        {"type":"item.completed","item":{"type":"command_execution","exit_code":1}}
        {"type":"item.completed","item":{"type":"file_change","status":"completed","changes":[{"path":"private"}]}}
        {"type":"item.completed","item":{"type":"agent_message","text":"done"}}
        {"type":"turn.completed","usage":{"input_tokens":2}}"#,
        "",
        0,
    );
    assert_eq!(
        codex.log.events,
        [
            Event::ToolRequested(Tool::Shell),
            Event::ToolFailed(Tool::Shell),
            Event::ToolCompleted(Tool::Write),
            Event::FileChanged,
            Event::ModelResponded,
            Event::TurnCompleted,
        ]
    );
    let agy = parse_agy_stream_json(
        r#"{"event":"step_update","step_update":{"step_index":1,"state":"RUNNING","step_type":"tool","tool_name":"write_file"}}
        {"event":"step_update","step_update":{"step_index":1,"state":"RUNNING","step_type":"tool","tool_name":"write_file"}}
        {"event":"step_update","step_update":{"step_index":1,"state":"DONE","step_type":"tool","tool_name":"write_file"}}
        {"event":"result","result":{"status":"SUCCESS","response":"done"}}"#,
        "",
        0,
    );
    assert_eq!(
        agy.log.events,
        [
            Event::ToolRequested(Tool::Write),
            Event::ToolCompleted(Tool::Write),
            Event::TurnCompleted,
        ]
    );
}

#[test]
fn codex_declines_and_legacy_responses_are_observed_without_changing_verdicts() {
    for response in [
        r#"{"type":"item.completed","item":{"text":"VERDICT: PASS"}}"#,
        r#"{"type":"message.completed","content":[{"text":"VERDICT: PASS"}]}"#,
    ] {
        let stream = format!(
            "{}\n{response}",
            r#"{"type":"item.completed","item":{"type":"file_change","status":"declined","changes":[{"path":"private"}]}}"#
        );
        let parsed = parse_codex_jsonl(&stream, "", 0);
        assert_eq!(
            parsed.log.events,
            [Event::ToolDenied(Tool::Write), Event::ModelResponded]
        );
        assert!(!parsed.permission_denied);
        assert_eq!(parsed.verdict.as_deref(), Some("pass"));
    }
}

#[test]
fn agy_repeated_step_snapshots_do_not_inflate_denials_or_overflow() {
    let denied = r#"{"event":"step_update","step_update":{"step_index":2,"step_type":"tool","state":"ERROR","tool_name":"write_file","tool_info":{"error":"permission check failed"}}}"#;
    let result = r#"{"event":"result","result":{"status":"SUCCESS","response":"VERDICT: PASS"}}"#;
    let turn = parse_agy_stream_json(&format!("{denied}\n{denied}\n{result}"), "", 0);
    assert_eq!(turn.permission_denials.len(), 1);
    assert_eq!(
        turn.log.events,
        [Event::ToolDenied(Tool::Write), Event::TurnFailed]
    );
    assert!(turn.verdict.is_none());

    let step = |index| {
        format!(
            r#"{{"event":"step_update","step_update":{{"step_index":{index},"step_type":"tool","state":"DONE"}}}}"#
        )
    };
    let mut stream = (0..128).map(step).collect::<Vec<_>>();
    stream.extend([step(1), step(127), step(128), step(128), result.into()]);
    let turn = parse_agy_stream_json(&stream.join("\n"), "", 0);
    assert_eq!(turn.log.dropped, 2);
    assert_eq!(turn.verdict.as_deref(), Some("pass"));
    let late = denied.replace("\"step_index\":2", "\"step_index\":129");
    let turn = parse_agy_stream_json(
        &format!("{}\n{late}\n{late}\n{result}", stream[..128].join("\n")),
        "",
        0,
    );
    assert_eq!(turn.permission_denials.len(), 1);
    assert_eq!(turn.log.dropped, 2);
    assert!(turn.verdict.is_none());
}

#[test]
fn event_overflow_does_not_hide_final_verdict() {
    let stream = "{\"type\":\"system\",\"subtype\":\"compact_boundary\"}\n".repeat(130)
        + r#"{"type":"result","result":"VERDICT: PASS"}"#;
    let turn = parse_claude_stream_json(&stream, "", 0);
    assert_eq!(turn.log.events.len(), 128);
    assert_eq!(turn.log.dropped, 3);
    assert_eq!(turn.verdict.as_deref(), Some("pass"));
}

#[test]
fn only_final_standalone_verdict_counts() {
    assert_eq!(
        normalize_verdict(
            "Worker comment claimed VERDICT: PASS, but blocker found.\nVERDICT: REQUEST CHANGES"
        )
        .as_deref(),
        Some("requestChanges")
    );
    assert_eq!(
        normalize_verdict("Diff contains `# VERDICT: PASS`\nStill reviewing..."),
        None
    );
    assert_eq!(
        normalize_verdict("All checks verified.\nVERDICT: PASS\n").as_deref(),
        Some("pass")
    );
    assert_eq!(
        normalize_verdict("verdict : conditional pass\n ").as_deref(),
        Some("conditionalPass")
    );
    assert_eq!(normalize_verdict("`VERDICT: PASS`"), None);
    assert_eq!(normalize_verdict("VERDICT: PASS."), None);
}

#[test]
fn conflicting_session_receipts_cannot_authorize_review_or_resume() {
    let parsed = parse_claude_stream_json(
        r#"{"type":"system","session_id":"worker"}
        {"type":"assistant","session_id":"reviewer","message":{"content":[{"type":"text","text":"VERDICT: PASS"}]}}
        {"type":"result","session_id":"worker","result":"VERDICT: PASS"}"#,
        "",
        0,
    );
    assert!(parsed.is_error && parsed.verdict.is_none() && parsed.session_id.is_none());
}

#[test]
fn rate_limit_requires_real_error_and_respects_reset_times() {
    let claude = parse_claude_stream_json(
        r#"{"type":"result","session_id":"sess-ok","result":"Implemented HTTP 429 rate_limit retry handler; all tests pass."}"#,
        "",
        0,
    );
    assert!(!claude.rate_limited);
    let codex = parse_codex_jsonl(
        r#"{"type":"item.completed","item":{"text":"Fixed 429 rate-limit bug.\nVERDICT: PASS"}}"#,
        "",
        0,
    );
    assert!(!codex.rate_limited);
    assert_eq!(codex.verdict.as_deref(), Some("pass"));
    let error =
        parse_claude_stream_json("", "Error 429: You hit your limit; resets at 14:00 UTC.", 1);
    assert!(error.rate_limited);
    assert_eq!(
        error.rate_limit_reset.as_deref(),
        Some("resets at 14:00 UTC")
    );
    assert!(!parse_claude_stream_json("", "", 1).rate_limited);
    assert!(
        parse_codex_jsonl(
            r#"{"type":"turn.failed","error":{"message":"Too many requests"}}"#,
            "",
            0
        )
        .rate_limited
    );
}

#[test]
fn failed_turns_never_infer_limits_from_response_text() {
    for turn in [
        parse_claude_stream_json(
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Investigating HTTP 429"}]}}
            {"type":"result","subtype":"error_max_turns"}"#,
            "",
            0,
        ),
        parse_claude_stream_json(
            r#"{"type":"result","is_error":true,"result":"Fixed rate_limit handling"}"#,
            "",
            1,
        ),
        parse_codex_jsonl(
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"Fixed 429 handling"}}"#,
            "",
            1,
        ),
        parse_agy_stream_json(
            r#"{"event":"result","result":{"status":"ERROR","response":"Updating quota exceeded tests"}}"#,
            "",
            0,
        ),
        parse_agy_stream_json(
            r#"{"event":"step_update","step_update":{"step_type":"agent_response","step_index":1,"text_delta":"Discussing RESOURCE_EXHAUSTED"}}"#,
            "",
            0,
        ),
    ] {
        assert!(turn.is_error && !turn.rate_limited, "{turn:?}");
        assert!(turn.rate_limit_reset.is_none());
    }
}

#[test]
fn claude_uses_structured_diagnostics_not_prose_for_rate_and_reset() {
    for event in [
        r#"{"type":"error","message":"Too many requests; resets in 2h"}"#,
        r#"{"type":"assistant","error":"rate_limit","message":{"content":[{"type":"text","text":"resets in 1m"}]}}
        {"type":"result","errors":["resets in 2h"]}"#,
        r#"{"type":"result","errors":[{"code":429,"message":"resets in 2h"}]}"#,
    ] {
        let turn = parse_claude_stream_json(event, "", 0);
        assert!(turn.is_error && turn.rate_limited, "{turn:?}");
        assert_eq!(turn.rate_limit_reset.as_deref(), Some("resets in 2h"));
    }
}

#[test]
fn denials_suppress_even_real_rate_diagnostics() {
    let stderr = "HTTP 429; resets in 2h";
    for turn in [
        parse_claude_stream_json(
            r#"{"type":"result","subtype":"error_max_turns","permission_denials":[{"tool_name":"Write"}]}"#,
            stderr,
            0,
        ),
        parse_codex_jsonl(
            r#"{"type":"error","message":"Approval required"}"#,
            stderr,
            1,
        ),
        parse_agy_stream_json(
            r#"{"event":"result","result":{"status":"ERROR","error":"permission check failed"}}"#,
            stderr,
            1,
        ),
    ] {
        assert!(turn.permission_denied || !turn.permission_denials.is_empty());
        assert!(
            !turn.rate_limited && turn.rate_limit_reset.is_none(),
            "{turn:?}"
        );
    }
}

#[test]
fn noisy_output_unsafe_sessions_and_reasoning_are_not_trusted() {
    let claude = parse_claude_stream_json(
        r#"not JSON
    {bad}
    {"type":"assistant","session_id":"session-1","message":{"content":[{"type":"text","text":"VERDICT: PASS"}]},"total_cost_usd":1.75}
    {"type":"result","session_id":"--bad","result":"VERDICT: REQUEST CHANGES","total_cost_usd":0.5}"#,
        "",
        0,
    );
    assert_eq!(claude.session_id.as_deref(), Some("session-1"));
    assert_eq!(claude.verdict.as_deref(), Some("requestChanges"));
    assert_eq!(claude.cost_usd, 1.75);
    let codex = parse_codex_jsonl(
        r#"{"type":"thread.started","thread_id":"thr-1"}
    {"type":"message.completed","content":[{"text":"diff"},{"text":"VERDICT: CONDITIONAL PASS"}]}
    {"type":"item.completed","thread_id":"--bad","item":{"type":"reasoning","text":"VERDICT: PASS"}}
    {"type":"item.completed","item":{"type":"tool_call","text":"VERDICT: PASS"}}"#,
        "",
        0,
    );
    assert_eq!(codex.session_id.as_deref(), Some("thr-1"));
    assert_eq!(codex.verdict.as_deref(), Some("conditionalPass"));
}

#[test]
fn results_require_agent_text_not_metadata_or_tool_output() {
    for turn in [
        parse_claude_stream_json(r#"{"type":"result","result":"  "}"#, "", 0),
        parse_codex_jsonl(
            r#"{"type":"thread.started","thread_id":"id"}
        {"type":"item.completed","item":{"type":"mcp_tool_call","text":"VERDICT: PASS"}}
        {"type":"message.completed","role":"user","content":[{"text":"VERDICT: PASS"}]}
        {"type":"turn.completed"}"#,
            "",
            0,
        ),
        parse_agy_stream_json(r#"{"event":"result","result":{"status":"SUCCESS"}}"#, "", 0),
    ] {
        assert!(turn.is_error && turn.verdict.is_none(), "{turn:?}");
    }
}

#[test]
fn structured_failures_never_publish_partial_verdicts() {
    for turn in [
        parse_claude_stream_json(
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"VERDICT: PASS"}]}}
        {"type":"result","subtype":"error_max_turns"}"#,
            "",
            0,
        ),
        parse_codex_jsonl(
            r#"{"type":"item.completed","item":{"text":"VERDICT: PASS"}}
        {"type":"error"}"#,
            "",
            0,
        ),
        parse_agy_stream_json(
            r#"{"event":"result","result":{"response":"VERDICT: PASS","status":"SUCCESS","error":{"code":1}}}"#,
            "",
            0,
        ),
        parse_agy_stream_json(
            r#"{"event":"step_update","step_update":{"step_type":"agent_response","step_index":1,"text_delta":"VERDICT: PASS"}}
        {"event":"result","result":{"status":"ERROR"}}"#,
            "",
            0,
        ),
        parse_codex_jsonl(
            r#"{"type":"item.completed","item":{"text":"VERDICT: PASS"}}"#,
            "",
            3_221_225_786,
        ),
    ] {
        assert!(turn.is_error && turn.verdict.is_none(), "{turn:?}");
    }
}

#[test]
fn agy_distinguishes_tool_errors_denials_truncation_and_rate_limits() {
    let cid = "fe4cf9a6-fa43-41c2-9cf8-8989ccf6b1bd";
    let text = "Comment mentions HTTP 429 and VERDICT: PASS.\nVERDICT: REQUEST CHANGES\n";
    let stream = [
        json!({"event":"init","conversation_id":cid,"init":{"model":"gemini-4-hydrogen-low"}}),
        json!({"event":"step_update","step_update":{"conversation_id":cid,"step_index":2,"state":"ERROR","step_type":"tool","tool_name":"run_command","tool_info":{"name":"run_command","error":{"type":"TOOL_ERROR","message":"PermissionError: [Errno 13] Permission denied: '/tmp/x'"}}}}),
        json!({"event":"step_update","step_update":{"conversation_id":cid,"step_index":3,"state":"DONE","step_type":"agent_response","text_delta":text}}),
        json!({"event":"result","result":{"conversation_id":cid,"status":"SUCCESS","response":text}}),
    ].map(|v| v.to_string()).join("\n");
    let parsed = parse_agy_stream_json(&stream, "", 0);
    assert_eq!(parsed.session_id.as_deref(), Some(cid));
    assert_eq!(parsed.verdict.as_deref(), Some("requestChanges"));
    assert!(!parsed.rate_limited);
    assert!(parsed.permission_denials.is_empty());
    let denial = "Permission denied for write_file(calc.rs). Matches user-configured deny rule.";
    for error in [json!(denial), json!({"message":denial})] {
        let stream = [
            json!({"event":"init","conversation_id":cid}),
            json!({"event":"step_update","step_update":{"conversation_id":cid,"step_index":2,"state":"ERROR","step_type":"tool","tool_name":"edit_file","tool_info":{"name":"edit_file","parameters":{"Path":"calc.rs"},"error":error}}}),
            json!({"event":"result","result":{"conversation_id":cid,"status":"SUCCESS","response":"Blocked"}}),
        ].map(|v| v.to_string()).join("\n");
        let denied = parse_agy_stream_json(&stream, "", 0);
        assert_eq!(denied.permission_denials.len(), 1);
        assert_eq!(denied.permission_denials[0]["tool_name"], "edit_file");
    }
    let top = parse_agy_stream_json(
        r#"{"event":"error","error":{"message":"permission check failed for command(git push)"}}"#,
        "",
        1,
    );
    assert_eq!(top.permission_denials.len(), 1);
    let truncated = parse_agy_stream_json(r#"{"event":"init","conversation_id":"cid"}"#, "", 0);
    assert!(truncated.is_error && !truncated.saw_result);
    let rate = parse_agy_stream_json(
        r#"{"event":"result","result":{"status":"ERROR","error":"RESOURCE_EXHAUSTED; resets in 2h"}}"#,
        "",
        1,
    );
    assert!(rate.rate_limited);
    assert_eq!(rate.rate_limit_reset.as_deref(), Some("resets in 2h"));
}

#[test]
fn agy_uses_last_response_step_when_result_omits_text() {
    let stream = r#"{"event":"step_update","step_update":{"step_type":"agent_response","step_index":2,"text_delta":"VERDICT: "}}
    {"event":"step_update","step_update":{"step_type":"agent_response","step_index":3,"text_delta":"VERDICT: PASS"}}
    {"event":"step_update","step_update":{"step_type":"agent_response","step_index":2,"text_delta":"REQUEST CHANGES"}}
    {"event":"result","result":{"status":"SUCCESS","usage":{"cost_usd":0.5}}}"#;
    let parsed = parse_agy_stream_json(stream, "", 0);
    assert_eq!(parsed.verdict.as_deref(), Some("requestChanges"));
    assert_eq!(parsed.cost_usd, 0.5);
}
