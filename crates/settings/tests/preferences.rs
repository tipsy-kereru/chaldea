use chaldea_settings::{resolve, Document, Scope, Snapshot, Source, Target, WriteAccess};
use serde_json::json;
use std::fs;

fn fixture() -> tempfile::TempDir {
    // macOS temp roots may be symlinks; the host must select a trusted root.
    let dir = std::env::temp_dir();
    #[cfg(unix)]
    let dir = dir.canonicalize().unwrap();
    tempfile::tempdir_in(dir).unwrap()
}

const CONFIRMED: WriteAccess = WriteAccess {
    authorized_control: true,
    reviewer: false,
    trusted_target: true,
    confirmed: true,
};

#[test]
fn preview_is_read_only_and_save_requires_fresh_authority() {
    let root = fixture();
    let s = Snapshot::load(Target::Project(root.path())).unwrap();
    let preview = || s.preview("mode", Some(json!("supervised"))).unwrap();
    assert_eq!(preview().scope(), Scope::Project);
    assert_eq!(preview().key(), "mode");
    assert_eq!(preview().old(), None);
    assert_eq!(preview().new_value(), Some(&json!("supervised")));
    assert_eq!(preview().path(), root.path().join(".chaldea-settings.json"));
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
    ] {
        assert!(preview().save(denied).is_err());
    }
    assert!(!s.preview("mode", None).unwrap().save(CONFIRMED).unwrap());
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
    assert!(preview().save(CONFIRMED).unwrap());
    assert!(s.preview("mode", None).unwrap().save(CONFIRMED).is_err());
    assert!(preview().save(CONFIRMED).is_err());
}

#[test]
fn reset_preserves_other_keys_and_opaque_project_state() {
    let root = fixture();
    let state = root.path().join(".chaldea");
    fs::write(&state, b"unrelated").unwrap();
    let target = Target::Project(root.path());
    let path = root.path().join(".chaldea-settings.json");
    fs::write(&path, br#"{"version":1,"mode":"off","max_rounds":2}"#).unwrap();
    let snapshot = Snapshot::load(target).unwrap();
    let reset = snapshot.preview("mode", None).unwrap();
    assert_eq!(reset.old(), Some(&json!("off")));
    assert_eq!(reset.after().get("mode"), None);
    let global = Document::parse(Scope::Global, br#"{"version":1,"mode":"manual"}"#).unwrap();
    let inherited = resolve(
        &global,
        reset.after(),
        &Document::empty(Scope::Session),
        &Document::empty(Scope::Host),
        true,
    )
    .unwrap();
    assert_eq!(inherited["mode"].value, "manual");
    assert_eq!(inherited["mode"].sources, [Source::Scope(Scope::Global)]);
    assert_eq!(inherited["max_rounds"].value, 2);
    assert!(reset.save(CONFIRMED).unwrap());
    let updated = Snapshot::load(target).unwrap();
    assert_eq!(updated.document().get("mode"), None);
    assert_eq!(updated.document().get("max_rounds"), Some(&json!(2)));
    assert_eq!(fs::read(state).unwrap(), b"unrelated");
}

#[test]
fn malformed_input_is_not_a_missing_optional_file() {
    let root = fixture();
    let bad = b"{not valid";
    for (target, file) in [
        (Target::Global(root.path()), "config.json"),
        (Target::Host(root.path()), "host.json"),
    ] {
        let path = root.path().join(file);
        fs::write(&path, bad).unwrap();
        assert!(Snapshot::load(target).is_err());
        assert_eq!(fs::read(path).unwrap(), bad);
    }
}
