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
mod schema;
mod storage;

pub use schema::*;

use anyhow::{ensure, Context, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The embedding host supplies trusted, absolute directories. Never derive them
/// from settings, prompt text or the most recently opened project.
#[derive(Clone, Copy, Debug)]
pub enum Target<'a> {
    Global(&'a Path),
    Project(&'a Path),
    Host(&'a Path),
}

/// A read-only snapshot. An absent file inherits; an invalid file is an error.
pub struct Snapshot {
    scope: Scope,
    path: PathBuf,
    original: Option<Vec<u8>>,
    document: Document,
}

impl Snapshot {
    pub fn load(target: Target<'_>) -> Result<Self> {
        let (scope, path) = match target {
            Target::Global(root) => (Scope::Global, root.join("config.json")),
            Target::Project(root) => (Scope::Project, root.join(".chaldea-settings.json")),
            Target::Host(root) => (Scope::Host, root.join("host.json")),
        };
        ensure!(path.is_absolute(), "settings root must be absolute");
        let original = storage::read(&path)?;
        let document = match &original {
            Some(bytes) => Document::parse(scope, bytes)
                .with_context(|| format!("invalid {scope:?} settings at {}", path.display()))?,
            None => Document::empty(scope),
        };
        Ok(Self {
            scope,
            path,
            original,
            document,
        })
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    /// `None` removes only this override. Resolve `after()` against the other
    /// scopes to show the inherited result before asking for confirmation.
    pub fn preview<'a>(&'a self, key: &'a str, value: Option<Value>) -> Result<Preview<'a>> {
        let mut after = self.document.clone();
        after.change(key, value)?;
        Ok(Preview {
            before: self,
            key,
            after,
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
}

pub struct Preview<'a> {
    before: &'a Snapshot,
    key: &'a str,
    after: Document,
}

impl Preview<'_> {
    pub fn scope(&self) -> Scope {
        self.before.scope
    }

    pub fn path(&self) -> &Path {
        &self.before.path
    }

    pub fn key(&self) -> &str {
        self.key
    }

    pub fn old(&self) -> Option<&Value> {
        self.before.document.get(self.key)
    }

    pub fn new_value(&self) -> Option<&Value> {
        self.after.get(self.key)
    }

    pub fn after(&self) -> &Document {
        &self.after
    }

    /// Apply exactly the previewed change. Returns false for an unchanged value.
    pub fn save(self, access: WriteAccess) -> Result<bool> {
        ensure!(!access.reviewer, "reviewers cannot save settings");
        ensure!(
            access.authorized_control,
            "explicit settings control required"
        );
        ensure!(access.trusted_target, "untrusted settings target");
        ensure!(access.confirmed, "confirm the settings preview first");
        let expected = self.before.original.as_deref();
        if self.old() == self.new_value() {
            ensure!(
                storage::read(self.path())?.as_deref() == expected,
                "stale settings preview"
            );
            return Ok(false);
        }
        storage::replace(self.path(), expected, &self.after.bytes()?)?;
        Ok(true)
    }
}
