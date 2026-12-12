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
    Submit { explicit: bool },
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
        let saved: Journal =
            serde_json::from_slice(bytes).context("invalid or pending emission")?;
        ensure!(
            saved.version == 1
                && saved.identity == identity
                && serde_json::to_vec(&saved)? == *bytes,
            "invalid emission journal"
        );
        saved
    } else {
        ensure!(
            !matches!(event, Event::Submit { .. }),
            "missing session start"
        );
        Journal {
            version: 1,
            identity: identity.clone(),
            emitted: None,
            compactions: BTreeSet::new(),
        }
    };
    if let Event::Compact(id) = event {
        ensure!(
            !id.trim().is_empty() && id.len() <= 256 && !id.chars().any(char::is_control),
            "ambiguous compact event"
        );
        if journal
            .compactions
            .insert(format!("{:x}", Sha256::digest(id)))
        {
            // Never evict an old event: its replay could silently undo retirement.
            if journal.compactions.len() > 128 {
                lock.replace(original.as_deref(), b"compaction limit")?;
                anyhow::bail!("start a new session after 128 compactions");
            }
            journal.emitted = None;
            // Context loss persists even if loading the new preferences fails.
            let lost = serde_json::to_vec(&journal)?;
            lock.replace(original.as_deref(), &lost)?;
            original = Some(lost);
        }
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
    journal.emitted = next;
    let bytes = serde_json::to_vec(&journal)?;
    if !changed {
        if original.as_ref() != Some(&bytes) {
            lock.replace(original.as_deref(), &bytes)?;
        }
        return Ok(());
    }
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
