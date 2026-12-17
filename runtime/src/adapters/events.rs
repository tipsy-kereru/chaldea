//! Closed vocabulary: never persist harness-supplied names, arguments, paths or output.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WritePolicy {
    ReadOnly,
    PathRules,
    PostAudit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    Read,
    Write,
    Shell,
    Search,
    Other,
}

impl Tool {
    pub(super) fn classify(name: &str) -> Self {
        match name {
            "Read" | "read" | "read_file" | "view_file" => Self::Read,
            "Edit"
            | "Write"
            | "NotebookEdit"
            | "edit"
            | "write"
            | "edit_file"
            | "write_file"
            | "apply_patch"
            | "replace_file_content"
            | "multi_replace_file_content" => Self::Write,
            "Bash" | "PowerShell" | "bash" | "command" | "run_command" => Self::Shell,
            "Grep" | "Glob" | "WebSearch" | "grep" | "glob" | "grep_search" | "find_by_name" => {
                Self::Search
            }
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "tool")]
pub enum Event {
    #[serde(rename = "model.responded")]
    ModelResponded,
    #[serde(rename = "tool.requested")]
    ToolRequested(Tool),
    #[serde(rename = "tool.completed")]
    ToolCompleted(Tool),
    #[serde(rename = "tool.failed")]
    ToolFailed(Tool),
    #[serde(rename = "tool.denied")]
    ToolDenied(Tool),
    #[serde(rename = "file.changed")]
    FileChanged,
    #[serde(rename = "context.compacted")]
    ContextCompacted,
    #[serde(rename = "turn.completed")]
    TurnCompleted,
    #[serde(rename = "turn.failed")]
    TurnFailed,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventLog {
    pub events: Vec<Event>,
    pub dropped: u64,
}

impl EventLog {
    pub(super) const LIMIT: usize = 128;

    pub(super) fn push(&mut self, event: Event) {
        if self.events.len() < Self::LIMIT {
            self.events.push(event);
        } else {
            self.dropped = self.dropped.saturating_add(1);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Execution {
    pub write_policy: WritePolicy,
    #[serde(flatten)]
    pub log: EventLog,
}

impl Execution {
    pub(crate) fn from_receipt(value: &serde_json::Value) -> Option<Self> {
        let entries = value["events"].as_array()?;
        if entries.len() > EventLog::LIMIT {
            return None;
        }
        Self::deserialize(value).ok()
    }
}
