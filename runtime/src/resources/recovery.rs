//! Read-only recovery advice never authorizes a retry or releases host capacity.
use super::{Guard, Limits, Permit, LEDGER};
use crate::models::{AttemptRecord, OutboxRecord, OutboxStatus, RunRecord};
use crate::process_fence::verify_process_exited;
use crate::store::{launch_allowed, validate_state_dir, verification_marker, StateStore};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) struct Activity {
    pub verification: bool,
    unsettled: bool,
}

impl Activity {
    pub fn inspect(
        store: &StateStore,
        run: &RunRecord,
        attempts: &[AttemptRecord],
        actions: &[OutboxRecord],
    ) -> Result<Self> {
        let marker = verification_marker(&store.state_dir, run);
        let verification = match fs::symlink_metadata(marker) {
            Ok(_) => true,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
            Err(err) => return Err(err.into()),
        };
        let unsettled = run.active_writer_attempt_id.is_some()
            || attempts.iter().any(|a| a.status != "exited")
            || actions.iter().any(|a| {
                matches!(
                    a.status,
                    OutboxStatus::DispatchedUnknown | OutboxStatus::ReconcileHold
                )
            });
        Ok(Self {
            verification,
            unsettled,
        })
    }

    pub fn advice(
        &self,
        run: &RunRecord,
        snapshot: &Value,
        eligible: bool,
        decision_blocked: bool,
    ) -> Value {
        let (route, reason) = if snapshot["manager_present"] == true {
            if snapshot["progress_stalled"] == true {
                (
                    "inspect",
                    "Manager holds the lease without recent progress; inspect before intervening",
                )
            } else {
                (
                    "observe",
                    "Manager holds the lease; do not start another manager",
                )
            }
        } else if snapshot["observation_changed"] == true {
            (
                "inspect",
                "State changed during observation; get fresh status before recovery",
            )
        } else if self.verification {
            (
                "inspect",
                "Check the outstanding verification process and receipt; keep its hold",
            )
        } else if self.unsettled {
            (
                "reconcile",
                "Confirm prior exits and effects through the original coordinator; do not resend",
            )
        } else if snapshot["session_hold"] == true {
            (
                "reconcile",
                "Check run-owned sessions and confirm their exits before recovery",
            )
        } else if !launch_allowed(run) || !snapshot["limits"]["stop_reason"].is_null() {
            ("stopped", "Terminal run or exhausted limit; no new turns")
        } else if decision_blocked {
            (
                "resolve_decision",
                "Review the exact pending decision before continuing",
            )
        } else if snapshot["waiting_reason"] == "waiting_event" {
            (
                "wait_event",
                "Preserve the event gate; rejoin the original request to watch it",
            )
        } else if !eligible {
            (
                "stopped",
                "No eligible work; check rejected tasks, dependencies and remaining turns",
            )
        } else {
            (
                "resume_original",
                "Recheck the original request, revision and limits; never create a replacement run",
            )
        };
        json!({"route":route, "reason":reason, "unsettled":self.unsettled})
    }
}

// Bind an otherwise anonymous reservation to the private database and this exact nonce.
// Older hosts still count it; missing proof never makes an old or foreign slot reclaimable.
fn owner_path(store: &StateStore, instance: &str, slot: &Path) -> PathBuf {
    let mut hash = Sha256::new();
    hash.update(store.db_path.as_os_str().as_encoded_bytes());
    hash.update([0]);
    hash.update(instance.as_bytes());
    hash.update([0]);
    hash.update(slot.file_name().unwrap().as_encoded_bytes());
    slot.join(format!("owner-{:x}", hash.finalize()))
}

impl Permit {
    pub fn for_run(
        limits: Option<&Limits>,
        role: &str,
        store: &StateStore,
        id: &str,
    ) -> Result<Self> {
        let mut permit = Self::reserve(limits, role)?;
        if let Some(slot) = &permit.slot {
            validate_state_dir(slot, &[])?;
            let instance = store
                .slot_instance(id, true)?
                .context("Missing run instance")?;
            let owner = owner_path(store, &instance, slot);
            fs::create_dir(&owner)?;
            permit.owner = Some(owner);
        }
        Ok(permit)
    }
}

fn intact(slot: &Path, owner: &Path) -> Result<bool> {
    validate_state_dir(owner, &[])?;
    let mut entries = fs::read_dir(slot)?;
    Ok(entries
        .next()
        .transpose()?
        .is_some_and(|e| e.path() == owner && owner.is_dir())
        && entries.next().is_none()
        && fs::read_dir(owner)?.next().is_none())
}

pub(super) fn remove_slot(slot: &Path, owner: Option<&Path>) -> Result<()> {
    validate_state_dir(slot, &[])?;
    if let Some(owner) = owner {
        ensure!(intact(slot, owner)?, "Unexpected reservation contents");
        fs::remove_dir(owner)?;
    }
    fs::remove_dir(slot)?;
    Ok(())
}

impl StateStore {
    pub(crate) fn with_slot_release<T>(
        &self,
        id: &str,
        root: &Path,
        change: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        ensure!(
            std::env::var_os("CHALDEA_MANAGED_TURN").is_none(),
            "Managed turns cannot release capacity"
        );
        // Don't let a handoff attach to a maintenance lease. Exclude session registrations
        // after waiting for admission, through the final check and removal.
        let _entry = self.entry_lock(id)?;
        let _manager = self.manager_lock(id)?;
        let _guard = Guard::lock(root)?;
        self.transaction(|_| change())
    }

    /// `release` is a single operator-approved slot name, never a path or a wildcard.
    pub fn resource_slots(&self, id: &str, release: Option<&str>) -> Result<Value> {
        crate::supervisor::validate_run_id(id)?;
        let settings = self.settings(&self.get_run(id)?)?;
        let configured = settings.is_some();
        let mut slots = Vec::new();
        let mut released = None;
        if let Some((host, _)) = settings {
            let root = host.join(LEDGER);
            if root.try_exists()? {
                if release.is_some() {
                    released = self.with_slot_release(id, &root, || {
                        self.scan_slots(id, &root, release, &mut slots)
                    })?;
                } else {
                    self.scan_slots(id, &root, None, &mut slots)?;
                }
            }
        }
        ensure!(
            release.is_none() || released.is_some(),
            "No matching reservation owned by this run"
        );
        Ok(json!({"run_id":id,"configured":configured,"slots":slots,"released":released}))
    }

    fn scan_slots(
        &self,
        id: &str,
        root: &Path,
        release: Option<&str>,
        slots: &mut Vec<Value>,
    ) -> Result<Option<String>> {
        let Some(instance) = self.slot_instance(id, false)? else {
            return Ok(None);
        };
        let run = self.get_run(id)?;
        let activity =
            Activity::inspect(self, &run, &self.list_attempts(id)?, &self.list_outbox(id)?)?;
        let hold = if release.is_none() && self.manager_present(id)? {
            Some("manager_present")
        } else if activity.verification {
            Some("verification_hold")
        } else if activity.unsettled {
            Some("reconciliation_required")
        } else if self.has_open_sessions(id)? {
            Some("session_exit_unconfirmed")
        } else {
            None
        };
        for item in fs::read_dir(root)? {
            let entry = item?;
            if entry.file_name() == "admission.lock" {
                continue;
            }
            let slot = entry.path();
            let name = slot
                .file_name()
                .unwrap()
                .to_str()
                .context("Invalid reservation")?;
            if release.is_some_and(|target| target != name) {
                continue;
            }
            let owner = owner_path(self, &instance, &slot);
            validate_state_dir(&owner, &[])?;
            if !owner.try_exists()? {
                continue;
            }
            let (_, _, _, pid, _) = super::parse_slot(name)?;
            ensure!(
                pid > 0 && entry.file_type()?.is_dir(),
                "Invalid reservation"
            );
            let reason = if !intact(&slot, &owner)? {
                Some("unexpected_contents")
            } else {
                hold.or_else(|| {
                    let exit = verify_process_exited(Some(pid), None);
                    (!exit.confirmed_exited).then_some(exit.reason)
                })
            };
            if release.is_some() {
                if let Some(reason) = reason {
                    anyhow::bail!("Reservation held: {reason}");
                }
                remove_slot(&slot, Some(&owner))?;
                return Ok(Some(name.to_owned()));
            }
            slots.push(json!({"slot":name,"supervisor_pid":pid,"hold":reason}));
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ActionKind, TaskSpec};
    use crate::session_ledger::{register_session, RegisterSession, SessionRole, SessionSurface};
    use crate::store::testing;
    use std::process::Stdio;

    #[test]
    fn stalled_lease_is_not_a_takeover_signal() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let store = StateStore::new(&temp.path().join("state"), &[])?;
        let task = TaskSpec {
            task_id: 1,
            title: "Inspect".into(),
            spec: "Read".into(),
            allowed_paths: vec![],
            dod_commands: vec![],
            verification: None,
            depends_on: vec![],
        };
        let repo = temp.path().join("repo");
        fs::create_dir(&repo)?;
        let run = store.create_run("held", &repo, &repo, "base", &[task], 1, 0.0, "mgr", None)?;
        let activity = Activity::inspect(&store, &run, &[], &[])?;
        for snapshot in [
            json!({"manager_present":true,"progress_stalled":true}),
            json!({"manager_present":false,"observation_changed":true}),
        ] {
            assert_eq!(
                activity.advice(&run, &snapshot, true, false)["route"],
                "inspect"
            );
        }
        Ok(())
    }

    #[test]
    fn only_confirmed_and_reconciled_run_capacity_can_be_reclaimed() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let base = temp.path().canonicalize()?;
        let repo = base.join("repo");
        let global = base.join("global");
        let host = base.join("host");
        for dir in [&repo, &global, &host] {
            fs::create_dir(dir)?;
        }
        testing::init_repo(&repo)?;
        let store = StateStore::new(&base.join("state"), &[&repo])?;
        let spec = TaskSpec {
            task_id: 1,
            title: "Task".into(),
            spec: "Read".into(),
            allowed_paths: vec![],
            dod_commands: vec![],
            verification: None,
            depends_on: vec![],
        };
        let id = "restart";
        let run = store.create_run(
            id,
            &repo,
            &repo,
            "base",
            std::slice::from_ref(&spec),
            4,
            1.0,
            "mgr",
            Some((&global, &host)),
        )?;
        let (host, mut view) = store.settings(&run)?.unwrap();
        let limits = Limits::take(host, &mut view, &repo);
        let mut live = Permit::for_run(Some(&limits), "worker", &store, id)?;
        let live_slot = live.slot.as_ref().unwrap().clone();
        let live_name = live_slot.file_name().unwrap().to_str().unwrap();
        assert!(store.resource_slots(id, Some(live_name)).is_err());
        live.started();
        live.finished();
        drop(live);
        assert!(!live_slot.exists());

        let mut child = crate::disk_gate::git_command()
            .arg("--version")
            .stdout(Stdio::null())
            .spawn()?;
        let pid = child.id();
        assert!(child.wait()?.success());
        let name = format!("reviewer.1.2.{pid}.{}", uuid::Uuid::new_v4().simple());
        let slot = limits.root.join(&name);
        fs::create_dir(&slot)?;
        let wrong = owner_path(&store, "another", &slot);
        fs::create_dir(&wrong)?;
        assert!(store.resource_slots(id, Some(&name)).is_err());
        assert!(wrong.exists());
        fs::remove_dir(&wrong)?;
        let key = store.slot_instance(id, false)?.unwrap();
        let owner = owner_path(&store, &key, &slot);
        fs::create_dir(&owner)?;
        let archive = base.join("original");
        fs::rename(&store.state_dir, &archive)?;
        {
            let replacement = StateStore::new(&store.state_dir, &[&repo])?;
            replacement.create_run(
                id,
                &repo,
                &repo,
                "base",
                &[spec],
                4,
                1.0,
                "mgr",
                Some((&global, &base.join("host"))),
            )?;
            assert_ne!(replacement.slot_instance(id, true)?.unwrap(), key);
            assert!(replacement.resource_slots(id, Some(&name)).is_err());
            assert!(owner.exists());
        }
        fs::rename(&store.state_dir, base.join("replacement"))?;
        fs::rename(archive, &store.state_dir)?;
        let lease = store.manager_lock(id)?;
        assert!(store.resource_slots(id, Some(&name)).is_err());
        drop(lease);
        let verification = verification_marker(&store.state_dir, &run);
        fs::create_dir(&verification)?;
        assert_eq!(
            store.resource_slots(id, None)?["slots"][0]["hold"],
            "verification_hold"
        );
        assert!(store.resource_slots(id, Some(&name)).is_err());
        fs::remove_dir(verification)?;
        fs::write(slot.join("foreign"), "keep")?;
        assert_eq!(
            store.resource_slots(id, None)?["slots"][0]["hold"],
            "unexpected_contents"
        );
        assert!(store.resource_slots(id, Some(&name)).is_err());
        assert!(owner.exists());
        assert_eq!(fs::read_to_string(slot.join("foreign"))?, "keep");
        fs::remove_file(slot.join("foreign"))?;
        assert_eq!(store.resource_slots(id, Some(&name))?["released"], name);
        assert!(!slot.exists());
        assert!(store.resource_slots(id, Some(&name)).is_err());

        fs::create_dir(&slot)?;
        fs::create_dir(&owner)?;
        register_session(
            &store,
            RegisterSession {
                run_id: id.into(),
                task_id: 1,
                role: SessionRole::Worker,
                surface: SessionSurface::OrcaWorker,
                handle: "owned-worker".into(),
                pid: None,
                pid_start_marker: None,
                keep_reason: None,
            },
        )?;
        let held = crate::orca_bridge::observe_run_snapshot(&store, id, false, None)?;
        assert_eq!(held["session_hold"], true);
        assert_eq!(held["recovery"]["route"], "reconcile");
        assert_eq!(
            store.resource_slots(id, None)?["slots"][0]["hold"],
            "session_exit_unconfirmed"
        );
        assert!(store.resource_slots(id, Some(&name)).is_err());
        let action = store
            .schedule_action(id, 1, 1, ActionKind::WorkerTurn, None, None)?
            .unwrap();
        store.dispatch_action(
            id,
            1,
            action.action_id,
            "worker",
            "claude",
            "model",
            "high",
            None,
        )?;
        store.cancel_run(id)?;
        assert_eq!(
            store.resource_slots(id, None)?["slots"][0]["hold"],
            "reconciliation_required"
        );
        assert!(store.resource_slots(id, Some(&name)).is_err());
        assert!(owner.exists());
        Ok(())
    }
}
