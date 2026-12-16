use chaldea_settings::{
    controls::{Capability, Host, Role},
    session::{ContextEvent, Delivery, Identity, Session, Subject},
    Roots, WriteAccess,
};
use serde_json::{json, Value};
use std::fs;

struct Fixture {
    tmp: tempfile::TempDir,
    id: Identity,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
        let tree = tmp.path().join("project");
        fs::create_dir(&tree).unwrap();
        let id = Identity {
            project: "p".into(),
            worktree: tree,
            harness: "test".into(),
            profile: "user".into(),
            native_session: "native".into(),
            branch: "main".into(),
            subject: Subject::Conversation,
        };
        Self { tmp, id }
    }

    fn roots(&self) -> Roots<'_> {
        Roots {
            global: self.tmp.path(),
            project: Some(&self.id.worktree),
            host: self.tmp.path(),
        }
    }

    fn new_session(&self) -> Session {
        Session::start(self.id.clone()).unwrap()
    }

    fn command(&self, s: &mut Session, event: u64, line: &str) -> anyhow::Result<Value> {
        s.invoke(
            self.roots(),
            &Host {
                harness: "test",
                role: Role::Worker,
                run: Some("active-run"),
                adapter: Capability::Interactive,
                last_delivery: Some("receipt"),
                enforcement: None,
                conflicts: &[],
                user_event: Some(event),
            },
            line,
            |_| panic!("not a durable control"),
        )
    }

    fn mode(&self, s: &mut Session) -> Value {
        self.command(s, 0, "chal:settings").unwrap()["mode"]["value"].clone()
    }
}

const EVENT: ContextEvent = ContextEvent {
    lifetime: 1,
    explicit_or_assigned: true,
    append_only: true,
};
const WRITE: WriteAccess = WriteAccess {
    authorized_control: true,
    reviewer: false,
    trusted_target: true,
    confirmed: true,
    coordinated_writers: true,
};

#[test]
fn restore_requires_every_identity_component_and_never_restores_authority() {
    let f = Fixture::new();
    let mut parent = f.new_session();
    f.command(&mut parent, 3, "chal:mode off").unwrap();
    let record = parent.checkpoint().unwrap();
    let value: Value = serde_json::from_slice(&record).unwrap();
    assert!(value.get("role").is_none() && value.get("run").is_none());
    for key in [
        "project",
        "worktree",
        "harness",
        "profile",
        "native_session",
        "branch",
        "subject",
    ] {
        let mut wrong = value.clone();
        wrong["identity"][key] = if key == "subject" {
            json!({"child":"child-1"})
        } else {
            json!("other")
        };
        assert!(
            Session::restore(f.id.clone(), &serde_json::to_vec(&wrong).unwrap()).is_err(),
            "{key}"
        );
    }
    for (key, bad) in [
        ("role", json!("coordinator")),
        ("version", json!(2)),
        ("preferences", json!(r#"{"version":1,"approval":"auto"}"#)),
    ] {
        let mut tampered = value.clone();
        tampered[key] = bad;
        assert!(Session::restore(f.id.clone(), &serde_json::to_vec(&tampered).unwrap()).is_err());
    }
    let mut resumed = Session::restore(f.id.clone(), &record).unwrap();
    assert_eq!(f.mode(&mut resumed), "off");
    assert!(f.command(&mut resumed, 3, "chal:mode supervised").is_err());
    let mut child = f.id.clone();
    child.subject = Subject::Child(String::new());
    assert!(Session::start(child.clone()).is_err());
    child.subject = Subject::Child("agent".into());
    assert!(Session::restore(child.clone(), &record).is_err());
    assert_eq!(f.mode(&mut Session::start(child).unwrap()), "auto");
}

#[test]
fn fork_uses_point_in_time_not_future_edits_or_inherited_defaults() {
    let f = Fixture::new();
    let mut parent = f.new_session();
    let before = parent.checkpoint().unwrap();
    f.command(&mut parent, 1, "chal:mode manual").unwrap();
    let at = parent.checkpoint().unwrap();
    f.command(&mut parent, 2, "chal:mode off").unwrap();
    let mut fork = Session::restore(f.id.clone(), &at)
        .unwrap()
        .fork("native".into(), "new".into())
        .unwrap();
    assert_eq!(f.mode(&mut fork), "manual");
    assert!(f.command(&mut fork, 1, "chal:mode off").is_err());
    f.command(&mut fork, 2, "chal:mode auto").unwrap();
    assert_eq!(f.mode(&mut parent), "off");
    fs::write(
        f.id.worktree.join(".chaldea-settings.json"),
        br#"{"version":1,"mode":"supervised"}"#,
    )
    .unwrap();
    let mut prior = Session::restore(f.id.clone(), &before).unwrap();
    assert_eq!(f.mode(&mut prior), "supervised");
    assert_eq!(f.mode(&mut fork), "auto");
    assert!(f.command(&mut prior, 0, "chal:mode auto").is_err());
    let other = Fixture::new();
    assert!(other.command(&mut prior, 1, "chal:mode off").is_err());
}

#[test]
fn memory_guidance_tracks_preferences_not_helpers_or_receipts() {
    let f = Fixture::new();
    let mut s = f.new_session();
    let path = f.id.worktree.join(".chaldea-settings.json");
    fs::write(&path, br#"{"version":1,"helpers":["mnemosyne"]}"#).unwrap();
    let initial = s.prompt_section(f.roots(), false).unwrap().unwrap();
    assert!(initial.contains("memory_sources=ai-memory") && initial.contains("recall=auto"));
    s.refresh(f.roots(), EVENT, |_| Ok(())).unwrap();
    fs::write(
        &path,
        br#"{"version":1,"memory_sources":"mnemosyne","recall":"focused"}"#,
    )
    .unwrap();
    s.refresh(f.roots(), EVENT, |change| {
        assert!(matches!(change, Delivery::AppendReplacement(text)
            if text.contains("memory_sources=mnemosyne") && text.contains("recall=focused")));
        Ok(())
    })
    .unwrap();
    let mut resumed = Session::restore(f.id.clone(), &s.checkpoint().unwrap()).unwrap();
    resumed
        .refresh(f.roots(), EVENT, |_| panic!("duplicate"))
        .unwrap();
    f.command(&mut resumed, 1, "chal:mode off").unwrap();
    assert!(resumed.prompt_section(f.roots(), true).unwrap().is_none());
}

#[test]
fn resume_and_compact_deliver_only_acknowledged_changes_and_retire_once() {
    let f = Fixture::new();
    let mut s = f.new_session();
    assert!(s
        .refresh(f.roots(), EVENT, |_| anyhow::bail!("not delivered"))
        .is_err());
    let accepted = |action| {
        assert!(matches!(action,Delivery::Set(text) if text.contains("auto")));
        Ok(())
    };
    assert!(s.refresh(f.roots(), EVENT, accepted).unwrap().changed);
    let mut restored = Session::restore(f.id.clone(), &s.checkpoint().unwrap()).unwrap();
    let duplicate = |_| panic!("duplicate delivery");
    assert!(
        !restored
            .refresh(f.roots(), EVENT, duplicate)
            .unwrap()
            .changed
    );
    let compact = ContextEvent {
        lifetime: 2,
        ..EVENT
    };
    assert!(
        restored
            .refresh(f.roots(), compact, accepted)
            .unwrap()
            .changed
    );
    assert!(
        !restored
            .refresh(f.roots(), compact, duplicate)
            .unwrap()
            .changed
    );
    assert!(restored.refresh(f.roots(), EVENT, duplicate).is_err());
    f.command(&mut restored, 1, "chal:mode off").unwrap();
    let retirement = restored
        .refresh(f.roots(), compact, |action| {
            assert!(matches!(action, Delivery::AppendRetirement(_)));
            Ok(())
        })
        .unwrap();
    assert!(retirement.changed && retirement.fresh_session_required);
    let again = restored.refresh(f.roots(), compact, duplicate).unwrap();
    assert!(!again.changed && again.fresh_session_required);
    assert!(
        !restored
            .refresh(
                f.roots(),
                ContextEvent {
                    lifetime: 3,
                    ..EVENT
                },
                duplicate
            )
            .unwrap()
            .fresh_session_required
    );
}

#[test]
fn replaceable_manual_section_requires_a_request_and_removes_only_its_own_guidance() {
    let f = Fixture::new();
    let mut s = f.new_session();
    f.command(&mut s, 1, "chal:mode manual").unwrap();
    let idle = ContextEvent {
        append_only: false,
        explicit_or_assigned: false,
        ..EVENT
    };
    assert!(!s.refresh(f.roots(), idle, |_| panic!()).unwrap().changed);
    s.refresh(
        f.roots(),
        ContextEvent {
            explicit_or_assigned: true,
            ..idle
        },
        |action| {
            assert!(matches!(action,Delivery::Set(t) if t.contains("manual")));
            Ok(())
        },
    )
    .unwrap();
    let removed = s
        .refresh(f.roots(), idle, |action| {
            assert_eq!(action, Delivery::Remove);
            Ok(())
        })
        .unwrap();
    assert!(removed.changed && !removed.fresh_session_required);
}

#[test]
fn append_replacement_retries_until_ack_and_reports_conflict_until_context_loss() {
    let f = Fixture::new();
    let mut s = f.new_session();
    let first = s.refresh(f.roots(), EVENT, |_| Ok(())).unwrap();
    assert!(first.changed && !first.fresh_session_required);
    f.command(&mut s, 1, "chal:mode manual").unwrap();
    let replacement = |action| {
        assert!(matches!(action, Delivery::AppendReplacement(text)
            if text.contains("Supersede") && text.contains("manual")));
    };
    assert!(s
        .refresh(f.roots(), EVENT, |action| {
            replacement(action);
            anyhow::bail!("not accepted")
        })
        .is_err());
    let accepted = s
        .refresh(f.roots(), EVENT, |action| {
            replacement(action);
            Ok(())
        })
        .unwrap();
    assert!(accepted.changed && accepted.fresh_session_required);
    let mut resumed = Session::restore(f.id.clone(), &s.checkpoint().unwrap()).unwrap();
    let repeat = resumed
        .refresh(f.roots(), EVENT, |_| panic!("already accepted"))
        .unwrap();
    assert!(!repeat.changed && repeat.fresh_session_required);
    let compact = ContextEvent {
        lifetime: 2,
        ..EVENT
    };
    assert!(resumed
        .refresh(f.roots(), compact, |_| anyhow::bail!("failed"))
        .is_err());
    let mut retry = Session::restore(f.id.clone(), &resumed.checkpoint().unwrap()).unwrap();
    assert!(retry
        .refresh(f.roots(), EVENT, |_| panic!("stale"))
        .is_err());
    let restored = retry
        .refresh(f.roots(), compact, |action| {
            assert!(matches!(action, Delivery::Set(text) if text.contains("manual")));
            Ok(())
        })
        .unwrap();
    assert!(restored.changed && !restored.fresh_session_required);
    assert!(
        !retry
            .refresh(f.roots(), compact, |_| panic!("duplicate"))
            .unwrap()
            .changed
    );
}

#[test]
fn private_state_is_isolated_bounded_and_rejects_stale_writers() {
    let f = Fixture::new();
    let root = f.tmp.path();
    assert!(Session::load_private(f.id.clone(), root).unwrap().is_none());
    let mut s = f.new_session();
    assert!(s.save_private(&f.id.worktree, WRITE).is_err());
    assert!(s
        .save_private(
            root,
            WriteAccess {
                reviewer: true,
                ..WRITE
            }
        )
        .is_err());
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    f.command(&mut s, 1, "chal:mode off").unwrap();
    s.save_private(root, WRITE).unwrap();
    let load = || Session::load_private(f.id.clone(), root).unwrap().unwrap();
    let mut stale = load();
    assert_eq!(f.mode(&mut stale), "off");
    f.command(&mut s, 2, "chal:mode supervised").unwrap();
    s.save_private(root, WRITE).unwrap();
    assert!(stale.save_private(root, WRITE).is_err());
    assert_eq!(f.mode(&mut load()), "supervised");
    let different = Identity {
        profile: "other".into(),
        ..f.id.clone()
    };
    assert!(Session::load_private(different, root).unwrap().is_none());
    assert!(Session::restore(f.id.clone(), &vec![0; 65537]).is_err());
}
