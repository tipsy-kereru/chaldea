//! Logical controls for a trusted host, not a parser for arbitrary prompt events.
use crate::{resolve, Document, Preview, Roots, Scope, Snapshot, WriteAccess};
use anyhow::{bail, ensure, Context, Result};
use serde::Serialize;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Unassigned,
    Coordinator,
    Worker,
    Reviewer,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    Static,
    Unavailable,
    Unverified,
    Interactive,
}

/// Supplied by the actual host, never decoded from the command. Receipt IDs
/// describe the last observations, not proof that a changed setting took effect.
pub struct Host<'a> {
    pub harness: &'a str,
    pub adapter: Capability,
    pub role: Role,
    pub run: Option<&'a str>,
    pub last_delivery: Option<&'a str>,
    pub enforcement: Option<&'a str>,
    pub conflicts: &'a [&'a str],
    /// Strictly increasing positive ID only for an authorized, direct human
    /// control in this session. None for text, reports, replay and other agents.
    pub user_event: Option<u64>,
}

/// One instance per exact conversation branch, never shared by child agents.
pub struct Controls {
    pub(crate) session: Document,
    pub(crate) last_event: u64,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            session: Document::empty(Scope::Session),
            last_event: 0,
        }
    }
}

fn scope(name: &str) -> Result<Scope> {
    match name {
        "global" => Ok(Scope::Global),
        "project" => Ok(Scope::Project),
        "session" => Ok(Scope::Session),
        "host" => Ok(Scope::Host),
        _ => bail!("unknown settings scope"),
    }
}

// Show the edited baseline as well as this session's possibly masked result.
// A user default must not inherit from the currently open project.
fn baseline(edit: &Preview<'_>) -> Result<Value> {
    let global = Document::empty(Scope::Global);
    let project = Document::empty(Scope::Project);
    let host = Document::empty(Scope::Host);
    let (g, p, h) = match edit.scope() {
        Scope::Global => (&edit.after, &project, &host),
        Scope::Project => (&edit.snapshot.global.document, &edit.after, &host),
        Scope::Host => (&global, &project, &edit.after),
        Scope::Session => unreachable!("session overrides are not persistent previews"),
    };
    let mut view = resolve(g, p, &Document::empty(Scope::Session), h, true)?;
    Ok(json!(view.remove(edit.key())))
}

impl Controls {
    pub fn session(&self) -> &Document {
        &self.session
    }

    fn configured(&self, snapshot: &Snapshot) -> Value {
        let mut scopes = json!({"session": self.session, "global": snapshot.global.document, "host": snapshot.host.document});
        if let Some(project) = &snapshot.project {
            scopes["project"] = json!(project.document);
        }
        scopes
    }

    /// Execute one logical operation. Keep identity, roots and session stable
    /// for the call. Show the exact preview as data and obtain fresh authority
    /// in `confirm`; return None to decline. Never derive approval from text.
    pub fn invoke(
        &mut self,
        roots: Roots<'_>,
        host: &Host<'_>,
        line: &str,
        confirm: impl FnOnce(&Value) -> Result<Option<WriteAccess>>,
    ) -> Result<Value> {
        ensure!(
            line.len() <= 256 && !line.chars().any(char::is_control),
            "expected one settings control"
        );
        if line.trim() == "chal:status" {
            let mut status = json!({
                "harness": host.harness, "adapter": host.adapter,
                "role": host.role, "run": host.run, "conflicts": host.conflicts,
                "configured": null, "loaded": null,
                "delivered": host.last_delivery, "enforced": host.enforcement,
            });
            match Snapshot::load(roots) {
                Ok(snapshot) => {
                    status["configured"] = self.configured(&snapshot);
                    status["loaded"] = json!(snapshot.effective(&self.session)?);
                }
                Err(error) => status["conflicts"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!(format!("{error:#}"))),
            }
            return Ok(status);
        }
        let words: Vec<_> = line.split_ascii_whitespace().collect();
        let (target, key, value) = match words.as_slice() {
            ["chal:settings"] => {
                return Ok(json!(Snapshot::load(roots)?.effective(&self.session)?))
            }
            ["chal:settings", "reset"] => {
                let snapshot = Snapshot::load(roots)?;
                let mut choices = self.configured(&snapshot);
                for layer in choices.as_object_mut().unwrap().values_mut() {
                    layer.as_object_mut().unwrap().remove("version");
                }
                return Ok(json!({"choices": choices}));
            }
            ["chal:settings", name] => {
                let scope = scope(name)?;
                if scope == Scope::Session {
                    return Ok(json!(self.session));
                }
                let mut reads = crate::storage::ReadSet::default();
                let layer = crate::Layer::load(&mut reads, roots, scope)?;
                reads.finish()?;
                return Ok(json!(layer.document));
            }
            ["chal:settings", "reset", name, key] => (scope(name)?, *key, None),
            ["chal:settings", name, key @ ("memory_sources" | "recall"), value] => {
                (scope(name)?, *key, Some(json!(value)))
            }
            ["chal:mode", mode] => (Scope::Session, "mode", Some(json!(mode))),
            ["chal:mode", "default", mode] => (Scope::Global, "mode", Some(json!(mode))),
            ["chal:mode", "project", mode] => (Scope::Project, "mode", Some(json!(mode))),
            _ => bail!("unknown settings control or arguments"),
        };
        ensure!(
            host.role != Role::Reviewer,
            "reviewers cannot save settings"
        );
        let event = host.user_event.context("direct human control required")?;
        ensure!(
            event > self.last_event,
            "replayed or stale settings control"
        );
        self.last_event = event;
        let snapshot = Snapshot::load(roots)?;
        if target == Scope::Session {
            let mut next = self.session.clone();
            next.change(key, value.clone())?;
            let effective = snapshot.effective(&next)?;
            let current = snapshot.effective(&self.session)?;
            let preview = json!({"scope": target, "target": "current_session", "key": key,
                "old": self.session.get(key), "new": value,
                "before": current.get(key), "after": effective.get(key)});
            if value.is_none() {
                let Some(access) = confirm(&preview)? else {
                    return Ok(json!({"applied": false, "preview": preview}));
                };
                access.require_confirmation()?;
                let fresh = Snapshot::load(roots)?;
                ensure!(
                    fresh.effective(&self.session)? == current
                        && fresh.effective(&next)? == effective,
                    "stale session reset preview"
                );
            }
            let changed = self.session != next;
            self.session = next;
            return Ok(
                json!({"applied": changed, "scope": target, "effective": effective,
                "change": preview}),
            );
        }
        let current = snapshot.effective(&self.session)?;
        let edit = snapshot.preview(&self.session, target, key, value)?;
        let preview = json!({"scope": target, "target": edit.path(), "key": key,
            "old": edit.old(), "new": edit.new_value(),
            "before": current.get(key), "after": edit.effective().get(key),
            "scope_after": baseline(&edit)?});
        let Some(access) = confirm(&preview)? else {
            return Ok(json!({"applied": false, "preview": preview}));
        };
        let effective = json!(edit.effective());
        let changed = edit.save(access, &self.session)?;
        Ok(json!({"applied": changed, "scope": target, "effective": effective}))
    }
}
