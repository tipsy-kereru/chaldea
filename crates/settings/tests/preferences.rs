use chaldea_settings::controls::{Capability, Controls, Host, Role};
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
fn competing_confirmations_commit_once_and_rollback_needs_a_fresh_preview() {
    let files = Files::new();
    let path = files.project.path().join(".chaldea-settings.json");
    let old = br#"{"version":1,"mode":"manual","max_rounds":2}"#;
    fs::write(&path, old).unwrap();
    let session = &files.session;
    let initial = Snapshot::load(files.roots()).unwrap();
    let edit = |mode| {
        initial
            .preview(session, Scope::Project, "mode", Some(json!(mode)))
            .unwrap()
    };
    let rollback = edit("manual");
    let edits = [edit("off"), edit("supervised")];
    let ready = std::sync::Barrier::new(2);
    let results = std::thread::scope(|scope| {
        let threads = edits.map(|preview| {
            let ready = &ready;
            scope.spawn(move || {
                ready.wait();
                preview.save(CONFIRMED, session)
            })
        });
        threads.map(|t| t.join().unwrap())
    });
    let winner = match results {
        [Ok(true), Err(_)] => "off",
        [Err(_), Ok(true)] => "supervised",
        other => panic!("expected exactly one committed preview: {other:?}"),
    };
    assert!(rollback.save(CONFIRMED, session).is_err());
    let fresh = Snapshot::load(files.roots()).unwrap();
    let restore = fresh
        .preview(session, Scope::Project, "mode", Some(json!("manual")))
        .unwrap();
    assert_eq!(restore.old(), Some(&json!(winner)));
    assert!(restore.save(CONFIRMED, session).unwrap());
    let restored: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(
        restored,
        serde_json::from_slice::<serde_json::Value>(old).unwrap()
    );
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

fn host(event: Option<u64>) -> Host<'static> {
    Host {
        harness: "test",
        role: Role::Unassigned,
        run: None,
        adapter: Capability::Static,
        last_delivery: None,
        enforcement: None,
        conflicts: &[],
        user_event: event,
    }
}

fn no_prompt(_: &serde_json::Value) -> anyhow::Result<Option<WriteAccess>> {
    panic!("not a confirmation operation")
}

#[test]
fn reads_never_prompt_or_create_state_and_report_only_observed_evidence() {
    let files = Files::new();
    let mut controls = Controls::default();
    let mut observer = host(None);
    observer.role = Role::Reviewer;
    observer.run = Some("work");
    let mut read = |cmd: &str| {
        controls
            .invoke(files.roots(), &observer, cmd, no_prompt)
            .unwrap()
    };
    for scope in ["session", "global", "host", "project"] {
        assert_eq!(
            read(&format!("chal:settings {scope}")),
            json!({"version":1})
        );
    }
    assert_eq!(
        read("chal:settings")["mode"],
        json!({"value":"auto","sources":["built_in"]})
    );
    let status = read("chal:status");
    assert_eq!(status["configured"]["project"], json!({"version":1}));
    assert_eq!(status["loaded"]["max_rounds"]["value"], 3);
    assert_eq!(
        status["loaded"]["memory_sources"]["sources"],
        json!(["built_in"])
    );
    assert_eq!(status["loaded"]["recall"]["sources"], json!(["built_in"]));
    assert_eq!(status["role"], "reviewer");
    assert_eq!(status["run"], "work");
    assert_eq!(status["adapter"], "static");
    assert!(status["delivered"].is_null() && status["enforced"].is_null());
    assert_eq!(read("chal:settings reset")["choices"]["project"], json!({}));
    for dir in [&files.global, &files.project, &files.host] {
        assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
    }
    observer.last_delivery = Some("delivery-7");
    observer.enforcement = Some("controller-3");
    observer.conflicts = &["gate unavailable"];
    let status = controls
        .invoke(files.roots(), &observer, "chal:status", no_prompt)
        .unwrap();
    assert_eq!(status["delivered"], "delivery-7");
    assert_eq!(status["enforced"], "controller-3");
    assert_eq!(status["conflicts"], json!(["gate unavailable"]));
}

#[test]
fn authorized_mode_is_session_only_and_cannot_be_replayed_or_quoted() {
    let files = Files::new();
    let mut controls = Controls::default();
    let mut reviewer = host(Some(10));
    reviewer.role = Role::Reviewer;
    for cmd in [
        "chal:mode supervised",
        "chal:mode default manual",
        "chal:mode project auto",
        "chal:settings reset session mode",
        "chal:settings project memory_sources both",
        "chal:settings global recall focused",
    ] {
        for actor in [&host(None), &reviewer] {
            assert!(controls
                .invoke(files.roots(), actor, cmd, no_prompt)
                .is_err());
        }
    }
    for (n, mode) in ["off", "auto", "supervised", "manual"].iter().enumerate() {
        let response = controls
            .invoke(
                files.roots(),
                &host(Some(n as u64 + 1)),
                &format!("chal:mode {mode}"),
                no_prompt,
            )
            .unwrap();
        assert_eq!(response["effective"]["mode"]["value"], *mode);
        assert_eq!(response["effective"]["mode"]["sources"], json!(["session"]));
    }
    assert!(controls
        .invoke(files.roots(), &host(Some(1)), "chal:mode off", no_prompt)
        .is_err());
    for (i, cmd) in [
        "chal:mode unattended",
        "quoted chal:mode auto",
        "chal:mode off\nchal:status",
        "chal:settings reset project approval",
        "chal:settings session memory_sources both",
        "chal:settings project memory_sources all",
        "chal:settings global recall always",
        "chal:settings project mode manual",
        "chal:settings reset global",
        "chal:mode auto now",
    ]
    .into_iter()
    .enumerate()
    {
        assert!(controls
            .invoke(files.roots(), &host(Some(5 + i as u64)), cmd, no_prompt)
            .is_err());
    }
    assert_eq!(controls.session().get("mode"), Some(&json!("manual")));
    assert_eq!(
        Controls::default()
            .invoke(files.roots(), &host(None), "chal:settings", no_prompt)
            .unwrap()["mode"]["value"],
        "auto"
    );
}

#[test]
fn memory_preferences_require_confirmation_and_inherit_independently() {
    let files = Files::new();
    let mut controls = Controls::default();
    let set = "chal:settings project memory_sources both";
    let denied = controls
        .invoke(files.roots(), &host(Some(1)), set, |p| {
            assert_eq!(p["scope_after"]["value"], "both");
            Ok(None)
        })
        .unwrap();
    assert_eq!(denied["applied"], false);
    assert!(!files.project.path().join(".chaldea-settings.json").exists());
    for (event, cmd) in [
        (2, "chal:settings global memory_sources off"),
        (3, "chal:settings global recall focused"),
        (4, set),
    ] {
        controls
            .invoke(files.roots(), &host(Some(event)), cmd, |_| {
                Ok(Some(CONFIRMED))
            })
            .unwrap();
    }
    let status = controls
        .invoke(files.roots(), &host(None), "chal:status", no_prompt)
        .unwrap();
    assert_eq!(status["loaded"]["memory_sources"]["value"], "both");
    assert_eq!(status["loaded"]["recall"]["value"], "focused");
    assert!(status["delivered"].is_null() && status["enforced"].is_null());
    let reset = "chal:settings reset project memory_sources";
    let result = controls
        .invoke(files.roots(), &host(Some(5)), reset, |_| {
            Ok(Some(CONFIRMED))
        })
        .unwrap();
    assert_eq!(
        result["effective"]["memory_sources"],
        json!({"value":"off","sources":["global"]})
    );
    for (event, key, inherited) in [(6, "memory_sources", "ai-memory"), (7, "recall", "auto")] {
        let command = format!("chal:settings reset global {key}");
        let result = controls
            .invoke(files.roots(), &host(Some(event)), &command, |p| {
                let fallback = json!({"value":inherited,"sources":["built_in"]});
                assert_eq!(p["after"], fallback);
                assert_eq!(p["scope_after"], fallback);
                Ok(Some(CONFIRMED))
            })
            .unwrap();
        assert_eq!(result["effective"][key]["value"], inherited);
    }
    let layer = controls
        .invoke(
            files.roots(),
            &host(None),
            "chal:settings global",
            no_prompt,
        )
        .unwrap();
    assert_eq!(layer, json!({"version":1}));
}

#[test]
fn each_durable_change_and_reset_requires_its_own_preview() {
    let files = Files::new();
    let mut controls = Controls::default();
    let run = |control: &mut Controls, n, cmd: &str| {
        control
            .invoke(files.roots(), &host(Some(n)), cmd, |_| Ok(Some(CONFIRMED)))
            .unwrap()
    };
    let project = files.project.path().join(".chaldea-settings.json");
    let default = "chal:mode default manual";
    let denied = controls
        .invoke(files.roots(), &host(Some(1)), default, |p| {
            assert_eq!(p["scope"], "global");
            assert_eq!(p["target"], json!(files.global.path().join("config.json")));
            assert!(p["old"].is_null());
            assert_eq!(p["new"], "manual");
            Ok(None)
        })
        .unwrap();
    assert_eq!(denied["applied"], false);
    assert!(!files.global.path().join("config.json").exists());
    assert!(controls
        .invoke(files.roots(), &host(Some(1)), default, no_prompt)
        .is_err());
    run(&mut controls, 2, default);
    run(&mut controls, 3, "chal:mode project supervised");
    run(&mut controls, 4, "chal:mode off");
    let reset = "chal:settings reset session mode";
    let result = controls
        .invoke(files.roots(), &host(Some(5)), reset, |preview| {
            assert_eq!(preview["old"], "off");
            assert_eq!(preview["after"]["value"], "supervised");
            Ok(Some(CONFIRMED))
        })
        .unwrap();
    assert_eq!(result["effective"]["mode"]["sources"], json!(["project"]));
    let cmd = "chal:settings reset project mode";
    let result = controls
        .invoke(files.roots(), &host(Some(6)), cmd, |p| {
            assert_eq!(p["target"], json!(project));
            assert_eq!(p["before"]["value"], "supervised");
            assert_eq!(p["after"]["value"], "manual");
            Ok(Some(CONFIRMED))
        })
        .unwrap();
    assert_eq!(result["effective"]["mode"]["sources"], json!(["global"]));
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&fs::read(project).unwrap()).unwrap(),
        json!({"version":1})
    );
}

#[test]
fn broken_requirements_are_visible_and_unrelated_layer_inspection_survives() {
    let files = Files::new();
    let mut controls = Controls::default();
    let path = files.host.path().join("host.json");
    fs::write(&path, br#"{"version":2}"#).unwrap();
    let status = controls
        .invoke(files.roots(), &host(None), "chal:status", no_prompt)
        .unwrap();
    assert!(status["loaded"].is_null());
    assert!(status["conflicts"][0]
        .as_str()
        .unwrap()
        .contains("unsupported settings version"));
    assert_eq!(
        controls
            .invoke(
                files.roots(),
                &host(None),
                "chal:settings global",
                no_prompt
            )
            .unwrap(),
        json!({"version":1})
    );
    assert!(controls
        .invoke(files.roots(), &host(Some(1)), "chal:mode off", no_prompt)
        .is_err());
    assert_eq!(fs::read(path).unwrap(), br#"{"version":2}"#);
}

#[test]
fn revoked_authority_or_changed_inheritance_invalidates_a_confirmed_reset() {
    let files = Files::new();
    let mut controls = Controls::default();
    controls
        .invoke(files.roots(), &host(Some(1)), "chal:mode off", no_prompt)
        .unwrap();
    let cmd = "chal:settings reset session mode";
    assert!(controls
        .invoke(files.roots(), &host(Some(2)), cmd, |_| Ok(Some(
            WriteAccess {
                reviewer: true,
                ..CONFIRMED
            }
        )))
        .is_err());
    assert!(controls
        .invoke(files.roots(), &host(Some(3)), cmd, |_| {
            fs::write(
                files.global.path().join("config.json"),
                br#"{"version":1,"mode":"manual"}"#,
            )?;
            Ok(Some(CONFIRMED))
        })
        .is_err());
    assert_eq!(controls.session().get("mode"), Some(&json!("off")));
}

#[test]
fn masked_resets_distinguish_scope_inheritance_from_active_session() {
    for (project, session) in [("manual", "off"), ("off", "manual")] {
        let files = Files::new();
        let mut controls = Controls::default();
        for (i, cmd) in [
            "chal:mode default supervised".to_owned(),
            format!("chal:mode project {project}"),
            format!("chal:mode {session}"),
        ]
        .iter()
        .enumerate()
        {
            controls
                .invoke(files.roots(), &host(Some(i as u64 + 1)), cmd, |_| {
                    Ok(Some(CONFIRMED))
                })
                .unwrap();
        }
        for (id, scope, inherited, source) in [
            (4, "global", "auto", "built_in"),
            (5, "project", "supervised", "global"),
        ] {
            let cmd = format!("chal:settings reset {scope} mode");
            let result = controls
                .invoke(files.roots(), &host(Some(id)), &cmd, |p| {
                    assert_eq!(p["before"], json!({"value":session,"sources":["session"]}));
                    assert_eq!(p["after"], p["before"]);
                    assert_eq!(
                        p["scope_after"],
                        json!({"value":inherited,"sources":[source]})
                    );
                    Ok((scope == "project").then_some(CONFIRMED))
                })
                .unwrap();
            assert_eq!(result["applied"], scope == "project");
        }
        let fresh = Controls::default()
            .invoke(files.roots(), &host(None), "chal:settings", no_prompt)
            .unwrap();
        assert_eq!(
            fresh["mode"],
            json!({"value":"supervised","sources":["global"]})
        );
    }
}
