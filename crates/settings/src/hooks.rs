//! Change-only guidance for explicitly enabled append-only command hooks.
//! The journal records successful stdout writes, not host delivery or authority.
use crate::session::{replacement, Guidance, Identity, Session, Subject, RETIREMENT};
use crate::{storage, Roots};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Clone, Copy)]
pub enum Event<'a> {
    Start,
    Resume,
    Compact(&'a str),
    /// Codex splits context loss and the next opportunity to send guidance.
    PostCompact(&'a str),
    Restore,
    /// Antigravity CLI has no compact event. Match a proposed step with Stop.
    PrepareCompact(&'a str),
    FinishCompact {
        confirmed: bool,
    },
    Submit {
        explicit: bool,
    },
    Child,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Section {
    Main(Guidance),
    Child,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    version: u8,
    identity: Identity,
    emitted: Option<Section>,
    compactions: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    compact_pending: bool,
}

const MAX_COMPACTIONS: usize = 128;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record<T> {
    journal: T,
    sha256: String,
}

impl Journal {
    // Detect accidental changes even when the result is still valid JSON.
    // This is not authentication: the directory must remain private.
    fn encode(&self) -> Result<Vec<u8>> {
        let hash = Sha256::digest(serde_json::to_vec(self)?);
        Ok(serde_json::to_vec(&Record {
            journal: self,
            sha256: format!("{hash:x}"),
        })?)
    }

    fn decode(bytes: &[u8], identity: &Identity) -> Result<Self> {
        let saved = serde_json::from_slice::<Record<Self>>(bytes)
            .context("invalid or pending emission")?
            .journal;
        let child = matches!(identity.subject, Subject::Child(_));
        ensure!(
            saved.version == 1
                && &saved.identity == identity
                && saved
                    .emitted
                    .is_none_or(|s| matches!(s, Section::Child) == child)
                && (!child || saved.compactions.is_empty())
                && (!saved.compact_pending
                    || (identity.harness == "agy" && !saved.compactions.is_empty()))
                && saved.compactions.len() <= MAX_COMPACTIONS
                && saved.compactions.iter().all(|s| s.len() == 64
                    && s.bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
                && saved.encode()? == bytes,
            "invalid emission journal"
        );
        Ok(saved)
    }
}

/// Use a dedicated private directory outside worktrees and preferences. Only
/// the owner may write it. Serialize host callbacks for a given conversation.
pub fn emit(
    identity: Identity,
    roots: Roots<'_>,
    state: &Path,
    event: Event<'_>,
    send: impl FnOnce(&str, bool) -> Result<()>,
) -> Result<()> {
    let child = matches!(identity.subject, Subject::Child(_));
    ensure!(
        child == matches!(event, Event::Child),
        "ambiguous hook subject"
    );
    let path = identity
        .private_path(state)?
        .with_extension("emission.json");
    let lock = storage::lock(&path)?;
    let mut original = storage::read(&path)?;
    let mut journal = if let Some(bytes) = &original {
        Journal::decode(bytes, &identity)?
    } else {
        ensure!(
            !matches!(
                event,
                Event::Submit { .. }
                    | Event::PostCompact(_)
                    | Event::Restore
                    | Event::PrepareCompact(_)
                    | Event::FinishCompact { .. }
            ),
            "missing session start"
        );
        Journal {
            version: 1,
            identity: identity.clone(),
            emitted: None,
            compactions: BTreeSet::new(),
            compact_pending: false,
        }
    };
    if matches!(event, Event::Restore) {
        ensure!(!journal.compactions.is_empty(), "missing compaction event");
    }
    if let Event::FinishCompact { confirmed } = event {
        if journal.compact_pending {
            journal.compact_pending = false;
            if confirmed {
                journal.emitted = None;
            }
            lock.replace(original.as_deref(), &journal.encode()?)?;
        }
        return Ok(());
    }
    if let Event::Compact(id) | Event::PostCompact(id) | Event::PrepareCompact(id) = event {
        ensure!(
            !id.trim().is_empty() && id.len() <= 256 && !id.chars().any(char::is_control),
            "ambiguous compact event"
        );
        if journal
            .compactions
            .insert(format!("{:x}", Sha256::digest(id)))
        {
            // Never evict an old event: its replay could silently undo retirement.
            if journal.compactions.len() > MAX_COMPACTIONS {
                lock.replace(original.as_deref(), b"compaction limit")?;
                anyhow::bail!("start a new session after 128 compactions");
            }
            if matches!(event, Event::PrepareCompact(_)) {
                journal.compact_pending = true;
                lock.replace(original.as_deref(), &journal.encode()?)?;
                return Ok(());
            }
            journal.emitted = None;
            // Context loss persists even if loading the new preferences fails.
            let lost = journal.encode()?;
            lock.replace(original.as_deref(), &lost)?;
            if matches!(event, Event::PostCompact(_)) {
                return Ok(());
            }
            original = Some(lost);
        } else if matches!(event, Event::PrepareCompact(_)) {
            return Ok(());
        } else if matches!(event, Event::PostCompact(_)) {
            // The host cannot distinguish a replay from two losses in one turn.
            anyhow::bail!("ambiguous repeated compaction");
        }
    }
    // A different invocation closes an unconfirmed attempt, even on read error.
    if journal.compact_pending {
        journal.compact_pending = false;
        let cleared = journal.encode()?;
        lock.replace(original.as_deref(), &cleared)?;
        original = Some(cleared);
    }
    let next = Session::start(identity)?
        .guidance(roots, matches!(event, Event::Submit { explicit: true }))?
        .map(|mode| {
            if child {
                Section::Child
            } else {
                Section::Main(mode)
            }
        });
    // A fork or an unjournaled resume can retain an older reminder.
    let inherited = original.is_none() && matches!(event, Event::Resume);
    let supersedes = inherited || journal.emitted.is_some();
    let changed = inherited || next != journal.emitted;
    if !changed {
        if original.is_none() {
            lock.replace(None, &journal.encode()?)?;
        }
        return Ok(());
    }
    journal.emitted = next;
    let bytes = journal.encode()?;
    let text = next.map(|mode| match mode {
        Section::Child => "Chaldea child: follow only your own trusted assignment. No parent authority or new permissions.",
        Section::Main(mode) => mode.text(),
    });
    // An interrupted pipe or crash cannot safely be treated as either accepted
    // or unsent. Fence retries until the operator reconciles the session.
    let pending = b"pending";
    lock.replace(original.as_deref(), pending)?;
    match text {
        Some(text) if supersedes => send(&replacement(text), true)?,
        Some(text) => send(text, false)?,
        None => send(RETIREMENT, true)?,
    }
    lock.replace(Some(pending), &bytes)
}
