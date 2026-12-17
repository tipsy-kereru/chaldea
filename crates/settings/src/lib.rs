//! Optional preferences, not a source of dispatch authority or host trust.
//!
//! The embedding host decides whether to opt in. Skip untrusted checkout files;
//! propagate load errors instead of substituting empty requirements. An empty
//! session has no durable overrides. For example, with no trusted project:
//!
//! ```
//! use chaldea_settings::{resolve, Document, Scope, Source};
//! let personal = Document::parse(Scope::Global, br#"{"version":1,"mode":"off"}"#)?;
//! let view = resolve(
//!     &personal,
//!     &Document::empty(Scope::Project),
//!     &Document::empty(Scope::Session),
//!     &Document::empty(Scope::Host),
//!     false,
//! )?;
//! assert_eq!(view["mode"].value, "off");
//! assert_eq!(view["mode"].sources, [Source::Scope(Scope::Global)]);
//! # Ok::<(), anyhow::Error>(())
//! ```
//!
//! Use an existing, private configuration directory for global settings, and a
//! separate machine-local one for host limits. Project preferences live beside
//! the project rules, never in the run store. On replacement keep the original
//! bytes in a sibling `.bak-…` file. Do not check backups or locks into Git.
//!
//! Writes require **all** writers to use this protocol. The host must hold
//! external editors, sync tools and checkout changes out of the participating
//! roots throughout save. If it cannot establish this, allow previews only.
//! Filesystem rename is not a compare-and-swap against independent writers.
pub mod controls;
pub mod handoff;
pub mod hooks;
pub mod policy_parser;
mod schema;
pub mod session;
mod storage;

pub use schema::*;

use anyhow::{ensure, Context, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Trusted absolute directories, not fields from a checkout or a prompt.
/// Omit a project that has not been independently trusted.
#[derive(Clone, Copy, Debug)]
pub struct Roots<'a> {
    pub global: &'a Path,
    pub project: Option<&'a Path>,
    pub host: &'a Path,
}

struct Layer {
    path: PathBuf,
    original: Option<Vec<u8>>,
    document: Document,
}

impl Layer {
    fn load(reads: &mut storage::ReadSet, roots: Roots<'_>, scope: Scope) -> Result<Self> {
        let path = match scope {
            Scope::Global => roots.global.join("config.json"),
            Scope::Host => roots.host.join("host.json"),
            Scope::Project => roots
                .project
                .context("no trusted project")?
                .join(".chaldea-settings.json"),
            Scope::Session => anyhow::bail!("session settings are not a file"),
        };
        ensure!(path.is_absolute(), "settings root must be absolute");
        let original = reads.read(&path)?;
        let document = match &original {
            Some(bytes) => Document::parse(scope, bytes)
                .with_context(|| format!("invalid {scope:?} settings at {}", path.display()))?,
            None => Document::empty(scope),
        };
        Ok(Self {
            path,
            original,
            document,
        })
    }
}

/// One consistent preview input. Writes validate all layers again under lock.
pub struct Snapshot {
    global: Layer,
    project: Option<Layer>,
    host: Layer,
}

impl Snapshot {
    pub fn load(roots: Roots<'_>) -> Result<Self> {
        let mut reads = storage::ReadSet::default();
        let snapshot = Self {
            global: Layer::load(&mut reads, roots, Scope::Global)?,
            project: roots
                .project
                .map(|_| Layer::load(&mut reads, roots, Scope::Project))
                .transpose()?,
            host: Layer::load(&mut reads, roots, Scope::Host)?,
        };
        reads.finish()?;
        Ok(snapshot)
    }

    fn layers(&self) -> impl Iterator<Item = (Scope, &Layer)> {
        [
            (Scope::Global, Some(&self.global)),
            (Scope::Project, self.project.as_ref()),
            (Scope::Host, Some(&self.host)),
        ]
        .into_iter()
        .filter_map(|(scope, layer)| layer.map(|l| (scope, l)))
    }

    fn layer(&self, scope: Scope) -> Result<&Layer> {
        self.layers()
            .find(|(s, _)| *s == scope)
            .map(|(_, layer)| layer)
            .context("scope is not a trusted persistent target")
    }

    pub fn document(&self, scope: Scope) -> Result<&Document> {
        Ok(&self.layer(scope)?.document)
    }

    pub fn effective(&self, session: &Document) -> Result<Resolved> {
        self.view(session, None)
    }

    fn view(&self, session: &Document, edit: Option<(Scope, &Document)>) -> Result<Resolved> {
        let empty;
        let project = match &self.project {
            Some(layer) => &layer.document,
            None => {
                empty = Document::empty(Scope::Project);
                &empty
            }
        };
        let select = |scope, current| match edit {
            Some((target, updated)) if target == scope => updated,
            _ => current,
        };
        resolve(
            select(Scope::Global, &self.global.document),
            select(Scope::Project, project),
            session,
            select(Scope::Host, &self.host.document),
            self.project.is_some(),
        )
    }

    /// `None` resets only this override. Show the effective result as well as
    /// the explicit values before accepting confirmation.
    pub fn preview<'a>(
        &'a self,
        session: &'a Document,
        scope: Scope,
        key: &'a str,
        value: Option<Value>,
    ) -> Result<Preview<'a>> {
        let target = self.layer(scope)?;
        let mut after = target.document.clone();
        after.change(key, value)?;
        let effective = self.view(session, Some((scope, &after)))?;
        Ok(Preview {
            snapshot: self,
            session,
            scope,
            target,
            key,
            after,
            effective,
        })
    }
}

/// Current trusted host evidence, never deserialized from a preference file.
#[derive(Clone, Copy, Debug)]
pub struct WriteAccess {
    pub authorized_control: bool,
    pub reviewer: bool,
    pub trusted_target: bool,
    pub confirmed: bool,
    /// True only while the host excludes all non-protocol writers, including
    /// editors and session changes. User confirmation alone is not exclusion.
    pub coordinated_writers: bool,
}

impl WriteAccess {
    fn require_confirmation(self) -> Result<()> {
        ensure!(!self.reviewer, "reviewers cannot save settings");
        ensure!(
            self.authorized_control,
            "explicit settings control required"
        );
        ensure!(self.trusted_target, "untrusted settings target");
        ensure!(self.confirmed, "confirm the settings preview first");
        Ok(())
    }
}

pub struct Preview<'a> {
    snapshot: &'a Snapshot,
    session: &'a Document,
    scope: Scope,
    target: &'a Layer,
    key: &'a str,
    after: Document,
    effective: Resolved,
}

impl Preview<'_> {
    pub fn scope(&self) -> Scope {
        self.scope
    }

    pub fn path(&self) -> &Path {
        &self.target.path
    }

    pub fn key(&self) -> &str {
        self.key
    }

    pub fn old(&self) -> Option<&Value> {
        self.target.document.get(self.key)
    }

    pub fn new_value(&self) -> Option<&Value> {
        self.after.get(self.key)
    }

    pub fn effective(&self) -> &Resolved {
        &self.effective
    }

    /// Apply exactly the previewed change. Returns false for an unchanged value.
    pub fn save(self, access: WriteAccess, current_session: &Document) -> Result<bool> {
        access.require_confirmation()?;
        ensure!(access.coordinated_writers, "writer isolation required");
        ensure!(self.session == current_session, "stale session preview");
        let changed = self.old() != self.new_value();
        let mut locks = Vec::new();
        if changed {
            for (_, layer) in self.snapshot.layers() {
                locks.push(storage::lock(&layer.path)?);
            }
        }
        for (_, layer) in self.snapshot.layers() {
            ensure!(
                storage::read(&layer.path)? == layer.original,
                "stale settings preview"
            );
        }
        if !changed {
            return Ok(false);
        }
        let lock = locks.iter().find(|l| l.path == self.path()).unwrap();
        lock.replace(self.target.original.as_deref(), &self.after.bytes()?)?;
        Ok(true)
    }
}
