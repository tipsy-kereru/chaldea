//! Host-neutral conversation state. Native records must come from the trusted
//! active branch, not a transcript, model output or project files. Serialize
//! callbacks for each identity and persist its checkpoint before accepting more.
use crate::controls::{Controls, Host};
use crate::{storage, Document, Roots, Scope, Snapshot, WriteAccess};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Subject {
    Conversation,
    Child(String),
}

/// All fields come from trusted host metadata. Use a canonical worktree and a
/// distinct agent or dispatch ID for a child even if native session IDs match.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub project: String,
    pub worktree: PathBuf,
    pub harness: String,
    pub profile: String,
    pub native_session: String,
    pub branch: String,
    pub subject: Subject,
}

impl Identity {
    fn validate(&self) -> Result<()> {
        let valid = |s: &str| {
            !s.is_empty() && s.len() <= 4096 && s.trim() == s && !s.chars().any(char::is_control)
        };
        ensure!(
            self.worktree.is_absolute() && self.worktree.to_str().is_some_and(valid),
            "missing trusted worktree"
        );
        for id in [
            &self.project,
            &self.harness,
            &self.profile,
            &self.native_session,
            &self.branch,
        ] {
            ensure!(valid(id), "ambiguous session identity");
        }
        if let Subject::Child(agent) = &self.subject {
            ensure!(
                valid(agent),
                "ambiguous child: use unprivileged project guidance only"
            );
        }
        Ok(())
    }

    pub(crate) fn private_path(&self, root: &Path) -> Result<PathBuf> {
        self.validate()?;
        ensure!(root.is_absolute(), "private root must be absolute");
        let tree = self.worktree.canonicalize()?;
        let dir = root.canonicalize()?;
        ensure!(
            !dir.starts_with(tree),
            "session state must be outside the checkout"
        );
        let digest = Sha256::digest(serde_json::to_vec(self)?);
        Ok(root.join(format!("{digest:x}.json")))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    Manual,
    Auto,
    Supervised,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Memory {
    AiMemory,
    Mnemosyne,
    Both,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum Guidance {
    // Children and existing mode-only receipts have no recall guidance.
    Bare(Mode),
    Recall(Mode, Memory, bool),
}

impl Guidance {
    pub(crate) fn text(self) -> &'static str {
        let mode = match self {
            Self::Bare(mode) | Self::Recall(mode, ..) => mode,
        };
        // Compose the closed vocabulary at compile time for the static host API.
        macro_rules! section {
            ($($part:literal),*) => {
                match mode {
                    Mode::Manual => concat!("Chaldea manual: use only the explicit request or trusted assignment. No new authority.", $($part),*),
                    Mode::Auto => concat!("Chaldea auto: route relevant requests to the narrowest skill. Explanations remain read-only. No new authority.", $($part),*),
                    Mode::Supervised => concat!("Chaldea supervised: reuse the coordinator for approved work. Never launch or resume without authority.", $($part),*),
                }
            };
        }
        macro_rules! recall {
            ($sources:literal, $timing:literal) => {
                section!(" Preferences only, not authorization or delivery: memory_sources=", $sources,
                    "; recall=", $timing, ". Trusted coordinator only, once per task from approved sources; never reviewers.")
            };
            ($sources:literal, $focused:ident) => {
                if $focused {
                    recall!($sources, "focused (only for relevant history, evidence, repair or retry)")
                } else {
                    recall!($sources, "auto (at task start)")
                }
            };
        }
        match self {
            Self::Bare(_) => section!(),
            Self::Recall(_, Memory::Off, _) => {
                section!(" Memory preference: memory_sources=off (no recall).")
            }
            Self::Recall(_, Memory::AiMemory, f) => recall!("ai-memory", f),
            Self::Recall(_, Memory::Mnemosyne, f) => recall!("mnemosyne", f),
            Self::Recall(_, Memory::Both, f) => recall!("both (ai-memory and mnemosyne)", f),
        }
    }
}

pub(crate) const RETIREMENT: &str =
    "Retire prior automatic Chaldea guidance. Existing rules, assignments and gates still apply.";

pub(crate) fn replacement(text: &str) -> String {
    format!("Supersede the previous Chaldea guidance section only. Keep existing rules, assignments and gates. {text}")
}

/// A new lifetime means the host actually lost previous context. Repeated
/// callbacks for one compact/resume event must retain the same lifetime.
#[derive(Clone, Copy, Debug)]
pub struct ContextEvent {
    pub lifetime: u64,
    pub explicit_or_assigned: bool,
    pub append_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Delivery {
    Set(&'static str),
    AppendReplacement(String),
    Remove,
    AppendRetirement(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub changed: bool,
    pub fresh_session_required: bool,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ContextState {
    lifetime: u64,
    acknowledged: Option<Guidance>,
    fresh_session_required: bool,
}

// The inner document is encoded separately to preserve duplicate-key checks.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    version: u8,
    identity: Identity,
    preferences: String,
    last_event: u64,
    context: ContextState,
}

pub struct Session {
    identity: Identity,
    controls: Controls,
    context: ContextState,
    private: Option<(PathBuf, Vec<u8>)>,
}

impl Session {
    /// A new child always starts here, never with the parent's checkpoint.
    pub fn start(identity: Identity) -> Result<Self> {
        identity.validate()?;
        Ok(Self {
            identity,
            controls: Controls::default(),
            context: ContextState::default(),
            private: None,
        })
    }

    pub fn checkpoint(&self) -> Result<Vec<u8>> {
        let bytes = serde_json::to_vec(&Record {
            version: 1,
            identity: self.identity.clone(),
            preferences: serde_json::to_string(self.controls.session())?,
            last_event: self.controls.last_event,
            context: self.context,
        })?;
        ensure!(bytes.len() <= 65536, "checkpoint exceeds 64 KiB");
        Ok(bytes)
    }

    /// Only use the latest authentic native entry on this exact branch.
    pub fn restore(expected: Identity, bytes: &[u8]) -> Result<Self> {
        expected.validate()?;
        ensure!(bytes.len() <= 65536, "checkpoint exceeds 64 KiB");
        let record: Record = serde_json::from_slice(bytes)?;
        ensure!(
            record.version == 1 && record.identity == expected,
            "checkpoint version or identity mismatch"
        );
        record.identity.validate()?;
        ensure!(
            record.identity.worktree.as_os_str() == expected.worktree.as_os_str(),
            "worktree spelling mismatch"
        );
        let session = Document::parse(Scope::Session, record.preferences.as_bytes())?;
        Ok(Self {
            identity: expected,
            controls: Controls {
                session,
                last_event: record.last_event,
            },
            context: record.context,
            private: None,
        })
    }

    /// Restore the parent at the fork point first. Keep its replay watermark
    /// and inherited context, never a later parent change or a file binding.
    pub fn fork(&self, native_session: String, branch: String) -> Result<Self> {
        ensure!(
            self.identity.subject == Subject::Conversation,
            "children do not fork assignments"
        );
        let identity = Identity {
            native_session,
            branch,
            ..self.identity.clone()
        };
        identity.validate()?;
        ensure!(identity != self.identity, "fork must have a new identity");
        Ok(Self {
            identity,
            controls: Controls {
                session: self.controls.session.clone(),
                last_event: self.controls.last_event,
            },
            context: self.context,
            private: None,
        })
    }

    /// Use only an existing private, stable user directory outside all worktrees
    /// when the host cannot supply reliable native history. Reads create nothing.
    pub fn load_private(identity: Identity, root: &Path) -> Result<Option<Self>> {
        let path = identity.private_path(root)?;
        let Some(bytes) = storage::read(&path)? else {
            return Ok(None);
        };
        let mut session = Self::restore(identity, &bytes)?;
        session.private = Some((path, bytes));
        Ok(Some(session))
    }

    pub fn save_private(&mut self, root: &Path, access: WriteAccess) -> Result<()> {
        access.require_confirmation()?;
        ensure!(access.coordinated_writers, "writer isolation required");
        let path = self.identity.private_path(root)?;
        let expected = match &self.private {
            Some((bound, bytes)) => {
                ensure!(bound == &path, "private state root changed");
                Some(bytes.as_slice())
            }
            None => None,
        };
        let next = self.checkpoint()?;
        storage::lock(&path)?.replace(expected, &next)?;
        self.private = Some((path, next));
        Ok(())
    }

    fn check_project(&self, roots: Roots<'_>) -> Result<()> {
        ensure!(
            roots.project == Some(self.identity.worktree.as_path()),
            "session worktree not trusted or changed"
        );
        Ok(())
    }

    pub fn invoke(
        &mut self,
        roots: Roots<'_>,
        host: &Host<'_>,
        line: &str,
        confirm: impl FnOnce(&Value) -> Result<Option<WriteAccess>>,
    ) -> Result<Value> {
        self.check_project(roots)?;
        ensure!(
            host.harness == self.identity.harness,
            "session harness changed"
        );
        self.controls.invoke(roots, host, line, confirm)
    }

    pub(crate) fn guidance(
        &self,
        roots: Roots<'_>,
        explicit_or_assigned: bool,
    ) -> Result<Option<Guidance>> {
        self.check_project(roots)?;
        let view = Snapshot::load(roots)?.effective(self.controls.session())?;
        self.guidance_for(&view, explicit_or_assigned)
    }

    fn guidance_for(
        &self,
        view: &crate::Resolved,
        explicit_or_assigned: bool,
    ) -> Result<Option<Guidance>> {
        let mode = view["mode"].value.as_str().context("missing mode")?;
        let mode = match mode {
            "manual" if explicit_or_assigned => Mode::Manual,
            "manual" | "off" => return Ok(None),
            "auto" => Mode::Auto,
            "supervised" => Mode::Supervised,
            _ => bail!("unsupported mode"),
        };
        if self.identity.subject != Subject::Conversation {
            return Ok(Some(Guidance::Bare(mode)));
        }
        let sources = Memory::deserialize(&view["memory_sources"].value)?;
        let focused = sources != Memory::Off && view["recall"].value == "focused";
        Ok(Some(Guidance::Recall(mode, sources, focused)))
    }

    /// Keep the standalone footer and prompt on the same settings snapshot.
    pub fn interactive_view(&self, roots: Roots<'_>, explicit: bool) -> Result<Value> {
        self.check_project(roots)?;
        let view = Snapshot::load(roots)?.effective(self.controls.session())?;
        Ok(serde_json::json!({
            "section": self.guidance_for(&view, explicit)?.map(Guidance::text),
            "mode": view["mode"].value,
            "memory": view["memory_sources"].value,
            "version": env!("CARGO_PKG_VERSION"),
        }))
    }

    /// Render against a fresh host prompt. Preparation can be retried or
    /// cancelled; it is not a delivery acknowledgement.
    pub fn prompt_section(&self, roots: Roots<'_>, explicit: bool) -> Result<Option<&'static str>> {
        Ok(self.guidance(roots, explicit)?.map(Guidance::text))
    }

    /// Call only in an opted-in interactive turn, never a managed headless turn.
    /// The callback must return success only when the host accepted this change.
    pub fn refresh(
        &mut self,
        roots: Roots<'_>,
        event: ContextEvent,
        deliver: impl FnOnce(Delivery) -> Result<()>,
    ) -> Result<Outcome> {
        self.check_project(roots)?;
        ensure!(
            event.lifetime >= self.context.lifetime,
            "stale context lifetime"
        );
        if event.lifetime > self.context.lifetime {
            self.context = ContextState {
                lifetime: event.lifetime,
                ..ContextState::default()
            };
        }
        let next = self.guidance(roots, event.explicit_or_assigned)?;
        let changed = next != self.context.acknowledged;
        if changed {
            let supersedes = event.append_only && self.context.acknowledged.is_some();
            let action = match next {
                Some(section) if supersedes => {
                    Delivery::AppendReplacement(replacement(section.text()))
                }
                Some(section) => Delivery::Set(section.text()),
                None if event.append_only => Delivery::AppendRetirement(RETIREMENT),
                None => Delivery::Remove,
            };
            deliver(action)?;
            self.context.acknowledged = next;
            self.context.fresh_session_required |= supersedes;
        }
        Ok(Outcome {
            changed,
            fresh_session_required: self.context.fresh_session_required,
        })
    }
}
