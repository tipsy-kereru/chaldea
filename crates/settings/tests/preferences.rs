use chaldea_settings::{Document, Roots, Scope, Snapshot, Source, WriteAccess};
use serde_json::json;
use std::fs;

fn fixture() -> tempfile::TempDir {
    let dir = std::env::temp_dir();
    #[cfg(unix)]
    let dir = dir.canonicalize().unwrap();
    tempfile::tempdir_in(dir).unwrap()
}

struct Files {
    global: tempfile::TempDir,
    project: tempfile::TempDir,
    host: tempfile::TempDir,
    session: Document,
}

impl Files {
    fn new() -> Self {
        Self {
            global: fixture(),
            project: fixture(),
            host: fixture(),
            session: Document::empty(Scope::Session),
        }
    }

    fn roots(&self) -> Roots<'_> {
        Roots {
            global: self.global.path(),
            project: Some(self.project.path()),
            host: self.host.path(),
        }
    }
}

const CONFIRMED: WriteAccess = WriteAccess {
    authorized_control: true,
    reviewer: false,
    trusted_target: true,
    confirmed: true,
    coordinated_writers: true,
};

#[test]
fn preview_is_read_only_and_save_requires_fresh_authority() {
    let files = Files::new();
    let root = files.project.path();
    let session = &files.session;
    let s = Snapshot::load(files.roots()).unwrap();
    let preview = || {
        s.preview(session, Scope::Project, "mode", Some(json!("supervised")))
            .unwrap()
    };
    assert_eq!(preview().scope(), Scope::Project);
    assert_eq!(preview().key(), "mode");
    assert_eq!(preview().old(), None);
    assert_eq!(preview().new_value(), Some(&json!("supervised")));
    assert_eq!(preview().path(), root.join(".chaldea-settings.json"));
    for denied in [
        WriteAccess {
            reviewer: true,
            ..CONFIRMED
        },
        WriteAccess {
            authorized_control: false,
            ..CONFIRMED
        },
        WriteAccess {
            trusted_target: false,
            ..CONFIRMED
        },
        WriteAccess {
            confirmed: false,
            ..CONFIRMED
        },
        WriteAccess {
            coordinated_writers: false,
            ..CONFIRMED
        },
    ] {
        assert!(preview().save(denied, session).is_err());
    }
    let reset = || s.preview(session, Scope::Project, "mode", None).unwrap();
    assert!(!reset().save(CONFIRMED, session).unwrap());
    let mut changed = session.clone();
    changed.change("mode", Some(json!("off"))).unwrap();
    assert!(preview().save(CONFIRMED, &changed).is_err());
    for dir in [root, files.global.path(), files.host.path()] {
        assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
    }
    assert!(preview().save(CONFIRMED, session).unwrap());
    assert!(reset().save(CONFIRMED, session).is_err());
    assert!(preview().save(CONFIRMED, session).is_err());
}

#[test]
fn reset_preserves_other_keys_and_opaque_project_state() {
    let files = Files::new();
    let state = files.project.path().join(".chaldea");
    fs::write(&state, b"unrelated").unwrap();
    let path = files.project.path().join(".chaldea-settings.json");
    fs::write(&path, br#"{"version":1,"mode":"off","max_rounds":2}"#).unwrap();
    fs::write(
        files.global.path().join("config.json"),
        br#"{"version":1,"mode":"manual"}"#,
    )
    .unwrap();
    let snapshot = Snapshot::load(files.roots()).unwrap();
    let reset = snapshot
        .preview(&files.session, Scope::Project, "mode", None)
        .unwrap();
    assert_eq!(reset.old(), Some(&json!("off")));
    assert_eq!(reset.new_value(), None);
    assert_eq!(reset.effective()["mode"].value, "manual");
    assert_eq!(
        reset.effective()["mode"].sources,
        [Source::Scope(Scope::Global)]
    );
    assert_eq!(reset.effective()["max_rounds"].value, 2);
    assert!(reset.save(CONFIRMED, &files.session).unwrap());
    let updated = Snapshot::load(files.roots()).unwrap();
    let project = updated.document(Scope::Project).unwrap();
    assert_eq!(project.get("mode"), None);
    assert_eq!(project.get("max_rounds"), Some(&json!(2)));
    assert_eq!(fs::read(state).unwrap(), b"unrelated");
}

#[test]
fn malformed_input_is_not_a_missing_optional_file() {
    for scope in [Scope::Global, Scope::Host, Scope::Project] {
        let files = Files::new();
        let path = match scope {
            Scope::Global => files.global.path().join("config.json"),
            Scope::Host => files.host.path().join("host.json"),
            _ => files.project.path().join(".chaldea-settings.json"),
        };
        let bad = b"{not valid";
        fs::write(&path, bad).unwrap();
        assert!(Snapshot::load(files.roots()).is_err());
        if scope == Scope::Project {
            let untrusted = Snapshot::load(Roots {
                project: None,
                ..files.roots()
            })
            .unwrap();
            assert!(untrusted
                .preview(&files.session, scope, "mode", None)
                .is_err());
        }
        assert_eq!(fs::read(path).unwrap(), bad);
    }
}

#[test]
fn changing_either_contributor_invalidates_the_other_reset() {
    use Scope::{Global, Project};
    for (a, b) in [(Global, Project), (Project, Global)] {
        let files = Files::new();
        let session = &files.session;
        let extra = br#"{"version":1,"required_gates":["security"]}"#;
        fs::write(files.global.path().join("config.json"), extra).unwrap();
        fs::write(files.project.path().join(".chaldea-settings.json"), extra).unwrap();
        let original = Snapshot::load(files.roots()).unwrap();
        let reset = |scope| {
            original
                .preview(session, scope, "required_gates", None)
                .unwrap()
        };
        let second = reset(b);
        let security = |view: &chaldea_settings::Resolved| {
            view["required_gates"]
                .value
                .as_array()
                .unwrap()
                .contains(&json!("security"))
        };
        assert!(security(second.effective()));
        assert!(reset(a).save(CONFIRMED, session).unwrap());
        assert!(second.save(CONFIRMED, session).is_err());
        let fresh = Snapshot::load(files.roots()).unwrap();
        assert!(security(&fresh.effective(session).unwrap()));
        let revised = fresh.preview(session, b, "required_gates", None).unwrap();
        assert!(!security(revised.effective()));
        assert!(revised.save(CONFIRMED, session).unwrap());
        let result = Snapshot::load(files.roots())
            .unwrap()
            .effective(session)
            .unwrap();
        assert_eq!(
            result["required_gates"].value,
            json!(["dod", "independent_review", "same_candidate"])
        );
    }
}

#[test]
fn independent_editor_prevents_overwrite_even_when_bytes_still_match() {
    let files = Files::new();
    let path = files.project.path().join(".chaldea-settings.json");
    let old = br#"{"version":1,"max_rounds":3}"#;
    let stricter = br#"{"version":1,"max_rounds":1}"#;
    fs::write(&path, old).unwrap();
    let snapshot = Snapshot::load(files.roots()).unwrap();
    let edit = || {
        snapshot
            .preview(
                &files.session,
                Scope::Project,
                "mode",
                Some(json!("manual")),
            )
            .unwrap()
    };
    let standalone_editor = WriteAccess {
        coordinated_writers: false,
        ..CONFIRMED
    };
    assert!(edit().save(standalone_editor, &files.session).is_err());
    assert_eq!(fs::read(&path).unwrap(), old);
    let preview = edit();
    fs::write(&path, stricter).unwrap();
    assert!(preview.save(CONFIRMED, &files.session).is_err());
    assert_eq!(fs::read(path).unwrap(), stricter);
}
