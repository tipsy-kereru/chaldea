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
    pub session_id: Option<String>,
    conflicting_session: bool,
    pub text: String,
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

    pub(super) fn cost(&mut self, cost: &Value) {
        if let Some(value) = cost.as_f64() {
            self.cost_usd = self.cost_usd.max(value);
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
        .rsplit([
            '\n', '\r', '\x0b', '\x0c', '\x1c', '\x1d', '\x1e', '\u{85}', '\u{2028}', '\u{2029}',
        ])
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
