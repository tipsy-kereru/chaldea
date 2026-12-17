use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::Path};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleBinding {
    pub harness: String,
    pub model: String,
    pub effort: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimePolicy {
    pub coordinator: RoleBinding,
    pub worker: RoleBinding,
    pub reviewer: RoleBinding,
    pub worker_fallback: Option<RoleBinding>,
    pub reviewer_fallback: Option<RoleBinding>,
    pub approval: String,
}

impl Default for RuntimePolicy {
    fn default() -> Self {
        Self {
            coordinator: RoleBinding::default(),
            worker: RoleBinding::default(),
            reviewer: RoleBinding::default(),
            worker_fallback: None,
            reviewer_fallback: None,
            approval: "ask".into(),
        }
    }
}

const START: &str = "<!-- chaldea-harness:start -->";
const END: &str = "<!-- chaldea-harness:end -->";
const REQUIRED: &[&str] = &[
    "coordinator",
    "reviewer",
    "worker hard",
    "worker light",
    "worker standard",
];
const OPTIONAL: &[&str] = &["research", "verify", "worker fallback", "reviewer fallback"];

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct PolicyParseError(pub String);

pub fn parse_harness_policy(agents_md_path: &Path, worker_tier: &str) -> Result<RuntimePolicy> {
    policy_from_bytes(&fs::read(agents_md_path)?, worker_tier)
}

pub fn policy_from_bytes(bytes: &[u8], worker_tier: &str) -> Result<RuntimePolicy> {
    ensure!(
        matches!(worker_tier, "light" | "standard" | "hard"),
        PolicyParseError(format!("Invalid worker tier: {worker_tier}"))
    );
    let text = std::str::from_utf8(bytes)?;
    let starts = text.matches(START).count();
    let ends = text.matches(END).count();
    ensure!(
        starts != 0 || ends != 0,
        PolicyParseError("No chaldea-harness policy block found".into())
    );
    ensure!(
        starts == 1 && ends == 1,
        PolicyParseError(format!(
            "Malformed chaldea-harness markers (start={starts}, end={ends})"
        ))
    );
    let (block, _) = text
        .split_once(START)
        .unwrap()
        .1
        .split_once(END)
        .ok_or_else(|| PolicyParseError("chaldea-harness markers are out of order".into()))?;
    let mut bindings = HashMap::new();
    let mut approval = None;
    for line in block.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let row = line.strip_prefix("- ").ok_or_else(|| {
            PolicyParseError(format!("Unexpected line in chaldea-harness block: {line}"))
        })?;
        let (key, val) = row
            .split_once(':')
            .ok_or_else(|| PolicyParseError(format!("Malformed row (missing ':'): {line}")))?;
        let (key, val) = (key.trim(), val.trim());
        if key == "approval" {
            ensure!(
                matches!(val, "auto" | "ask"),
                PolicyParseError(format!(
                    "Invalid approval value '{val}' (expected 'auto' or 'ask')"
                ))
            );
            ensure!(
                approval.is_none(),
                PolicyParseError("Duplicate approval row".into())
            );
            approval = Some(val);
            continue;
        }
        ensure!(
            REQUIRED.contains(&key) || OPTIONAL.contains(&key),
            PolicyParseError(format!("Unknown chaldea-harness role row: '{key}'"))
        );
        ensure!(
            !bindings.contains_key(key),
            PolicyParseError(format!("Duplicate role row: '{key}'"))
        );
        let mut parts = val.split(" · ").map(str::trim);
        let binding = match (parts.next(), parts.next(), parts.next(), parts.next()) {
            (Some(harness), Some(model), Some(effort), None)
                if !harness.is_empty() && !model.is_empty() && !effort.is_empty() =>
            {
                RoleBinding {
                    harness: harness.into(),
                    model: model.into(),
                    effort: effort.into(),
                }
            }
            _ => anyhow::bail!(PolicyParseError(format!(
                "Malformed binding for '{key}': expected 'harness · model · effort', got '{val}'"
            ))),
        };
        bindings.insert(key, binding);
    }
    let missing: Vec<_> = REQUIRED
        .iter()
        .copied()
        .filter(|key| !bindings.contains_key(key))
        .collect();
    ensure!(
        missing.is_empty(),
        PolicyParseError(format!(
            "Missing required chaldea-harness rows: {}",
            missing.join(", ")
        ))
    );
    Ok(RuntimePolicy {
        coordinator: bindings.remove("coordinator").unwrap(),
        worker: bindings
            .remove(format!("worker {worker_tier}").as_str())
            .unwrap(),
        reviewer: bindings.remove("reviewer").unwrap(),
        worker_fallback: bindings.remove("worker fallback"),
        reviewer_fallback: bindings.remove("reviewer fallback"),
        // Older policies do not implicitly gain unattended auto-approval.
        approval: approval.unwrap_or("ask").into(),
    })
}
