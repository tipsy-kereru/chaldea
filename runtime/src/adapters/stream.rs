use super::{Event, EventLog, Tool};
use anyhow::{ensure, Result};
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

static RATE_LIMIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)rate[\s_-]?limit|usage[\s_-]?limit|hit your limit|quota exceeded|resource[\s_-]?exhausted|too many requests|\b429\b").unwrap()
});
static RESET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)resets?\s+(?:at|in)\s+[^\n.;]+").unwrap());
static VERDICT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^VERDICT\s*:\s*(PASS|CONDITIONAL PASS|REQUEST CHANGES)$").unwrap()
});

#[derive(Debug, Default)]
pub struct ParsedTurn {
    pub log: EventLog,
    pub session_id: Option<String>,
    conflicting_session: bool,
    pub text: String,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub observed_cost_usd: Option<f64>,
    pub(super) cost_complete: Option<bool>,
    pub cost_usd: f64,
    pub is_error: bool,
    pub saw_result: bool,
    pub errors: Vec<String>,
    pub permission_denials: Vec<Value>,
    pub permission_denied: bool,
    pub rate_limited: bool,
    pub rate_limit_reset: Option<String>,
    pub verdict: Option<String>,
}

impl ParsedTurn {
    pub(super) fn session(&mut self, id: &Value) {
        if let Some(id) = id.as_str().filter(|id| safe_token(id)) {
            if let Some(old) = &self.session_id {
                self.conflicting_session |= old != id;
            } else {
                self.session_id = Some(id.into());
            }
        }
    }

    pub(super) fn tokens(&mut self, usage: &Value) {
        // Terminal usage is a snapshot, not a delta; cached tokens are not additive.
        self.input_tokens = self.input_tokens.max(usage["input_tokens"].as_u64());
        self.output_tokens = self.output_tokens.max(usage["output_tokens"].as_u64());
    }

    pub(super) fn cost(&mut self, cost: &Value) {
        if let Some(value) = cost.as_f64().filter(|v| v.is_finite() && *v >= 0.0) {
            self.cost_usd = self.cost_usd.max(value);
            self.observed_cost_usd = Some(self.cost_usd);
        }
    }

    pub(super) fn finish(mut self, exit_code: i64, stderr: &str) -> Self {
        if self.conflicting_session {
            self.session_id = None;
            self.errors.push("Conflicting harness session IDs".into());
        }
        self.is_error |= exit_code != 0 || !self.errors.is_empty();
        let denied = self.permission_denied || !self.permission_denials.is_empty();
        // Only harness diagnostics can authorize fallback, never a response or a denied turn.
        if self.is_error && !denied {
            let mut diagnostics = self.errors.iter().map(String::as_str).chain([stderr]);
            self.rate_limited = diagnostics.clone().any(|msg| RATE_LIMIT.is_match(msg));
            if self.rate_limited {
                self.rate_limit_reset = diagnostics
                    .find_map(|msg| RESET.find(msg))
                    .map(|m| m.as_str().trim().into());
            }
        }
        if self.text.is_empty() {
            self.is_error = true;
        } else if !self.is_error && !denied {
            self.verdict = normalize_verdict(&self.text);
        }
        if denied {
            if self.permission_denials.is_empty() {
                self.log.push(Event::ToolDenied(Tool::Other));
            }
            for denial in &self.permission_denials {
                let tool = Tool::classify(denial["tool_name"].as_str().unwrap_or_default());
                self.log.push(Event::ToolDenied(tool));
            }
        }
        if self.is_error || denied {
            self.log.push(Event::TurnFailed);
        } else if self.saw_result {
            self.log.push(Event::TurnCompleted);
        }
        self
    }
}

pub(super) fn events(stdout: &str) -> impl Iterator<Item = Value> + '_ {
    stdout
        .lines()
        .map(str::trim)
        .filter(|s| s.starts_with('{'))
        .filter_map(|s| serde_json::from_str(s).ok())
}

pub(super) fn normalize_verdict(message: &str) -> Option<String> {
    let last = message
        .rsplit(crate::rework::BREAKS)
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    let matched = VERDICT.captures(last)?;
    Some(
        match matched[1].to_ascii_uppercase().as_str() {
            "PASS" => "pass",
            "CONDITIONAL PASS" => "conditionalPass",
            _ => "requestChanges",
        }
        .into(),
    )
}

fn safe_token(value: &str) -> bool {
    (1..=128).contains(&value.len())
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.:/@-".contains(&b))
}

pub(super) fn validate_cli_token(value: &str, label: &str) -> Result<()> {
    ensure!(
        safe_token(value),
        "Unsafe {label} value rejected: {value:?}"
    );
    Ok(())
}

pub(super) fn is_alias(value: &str) -> bool {
    matches!(value, "" | "inherit-parent" | "harness-default" | "default")
}

// Decision targets retain the original JSON comma/colon spacing before the 200-character cut.
pub(super) fn permission_target(value: &Value) -> String {
    struct Spaced;
    impl serde_json::ser::Formatter for Spaced {
        fn begin_array_value<W: ?Sized + std::io::Write>(
            &mut self,
            out: &mut W,
            first: bool,
        ) -> std::io::Result<()> {
            if first {
                Ok(())
            } else {
                out.write_all(b", ")
            }
        }
        fn begin_object_key<W: ?Sized + std::io::Write>(
            &mut self,
            out: &mut W,
            first: bool,
        ) -> std::io::Result<()> {
            self.begin_array_value(out, first)
        }
        fn begin_object_value<W: ?Sized + std::io::Write>(
            &mut self,
            out: &mut W,
        ) -> std::io::Result<()> {
            out.write_all(b": ")
        }
    }
    use serde::Serialize;
    let mut bytes = Vec::new();
    value
        .serialize(&mut serde_json::Serializer::with_formatter(
            &mut bytes, Spaced,
        ))
        .unwrap();
    let mut text = String::from_utf8(bytes).unwrap();
    text.truncate(limit(&text, 200).len());
    text
}

pub(super) fn limit(text: &str, chars: usize) -> &str {
    match text.char_indices().nth(chars) {
        Some((idx, _)) => &text[..idx],
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        agy::parse_agy_stream_json, claude::parse_claude_stream_json, codex::parse_codex_jsonl,
    };

    #[test]
    fn terminal_usage_preserves_zero_and_does_not_sum_snapshots() {
        let claude = parse_claude_stream_json(
            r#"{"type":"assistant","message":{"usage":{"input_tokens":50,"output_tokens":4}}}
            {"type":"result","result":"done","usage":{"input_tokens":7,"output_tokens":0},"total_cost_usd":0}
            {"type":"result","result":"done","usage":{"input_tokens":7,"output_tokens":0},"total_cost_usd":0}"#,
            "",
            0,
        );
        assert_eq!(claude.input_tokens, Some(7));
        assert_eq!(claude.output_tokens, Some(0));
        assert_eq!(claude.observed_cost_usd, Some(0.0));

        let codex = parse_codex_jsonl(
            r#"{"type":"item.completed","item":{"text":"done"}}
            {"type":"turn.completed","usage":{"input_tokens":12,"cached_input_tokens":9,"output_tokens":3}}"#,
            "",
            0,
        );
        assert_eq!(codex.input_tokens, Some(12));
        assert_eq!(codex.output_tokens, Some(3));
        assert_eq!(codex.observed_cost_usd, None);
        assert_eq!(codex.cost_usd, 0.0);

        let agy = parse_agy_stream_json(
            r#"{"event":"result","result":{"status":"SUCCESS","response":"done","usage":{"input_tokens":0,"output_tokens":2,"cost_usd":0.25}}}"#,
            "",
            0,
        );
        assert_eq!(agy.input_tokens, Some(0));
        assert_eq!(agy.output_tokens, Some(2));
        assert_eq!(agy.observed_cost_usd, Some(0.25));
        assert_eq!(agy.cost_usd, 0.25);
    }

    #[test]
    fn invalid_or_missing_usage_is_not_measured_zero() {
        let turn = parse_claude_stream_json(
            r#"{"type":"result","result":"done","usage":{"input_tokens":-1,"output_tokens":0.5},"total_cost_usd":-1}
            {"type":"result","result":"done","usage":{"input_tokens":null,"output_tokens":"0"}}"#,
            "",
            0,
        );
        assert_eq!(turn.input_tokens, None);
        assert_eq!(turn.output_tokens, None);
        assert_eq!(turn.observed_cost_usd, None);
        assert_eq!(turn.cost_usd, 0.0);
    }
}
