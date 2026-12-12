use super::*;
use std::time::Duration;

const ONLY: &str = "--project-state-only";
const CONCURRENT: &[u8] = b"independent concurrent consumer state";

#[test]
fn project_state_files_and_directories_preserve_exact_backups() {
    let f = Fixture::new();
    for name in [".caldea", ".calidea"] {
        for directory in [false, true] {
            let project = f.root.join(format!("{name}{directory}"));
            let src = project.join(name);
            let dst = project.join(".chaldea");
            let backup = project.join(format!("{name}-backup.1"));
            let data = |p: &Path| {
                if directory {
                    p.join("nested/state.bin")
                } else {
                    p.to_owned()
                }
            };
            let bytes = b"\x00\xff\r\nopaque .caldea/.calidea user bytes\n";
            write(data(&src), bytes);
            if directory {
                mkdir(src.join("empty"));
            }
            let permissions = restrict(&data(&src));
            let modified = mtime(&data(&src));
            let occupied = project.join(format!("{name}-backup"));
            write(&occupied, "keep existing backup");
            let custom = project.join("custom-config.json");
            write(&custom, r#"{"path": ".caldea/private"}"#);
            let before = f.snapshot();
            assert!(f
                .run(&["--project", s(&project), "--check"], 1)
                .0
                .contains("STATE_MIGRATION:"));
            assert_eq!(before, f.snapshot());
            f.run(&["--project", s(&project)], 0);
            assert!(!src.exists());
            for path in [&dst, &backup] {
                assert_eq!(read(data(path)), bytes);
                if directory {
                    assert!(path.join("empty").is_dir());
                }
            }
            assert_eq!(mtime(&data(&dst)), modified);
            assert_eq!(mode(&data(&dst)), permissions);
            assert_eq!(read(occupied), b"keep existing backup");
            assert_eq!(text(custom), r#"{"path": ".caldea/private"}"#);
            let before = f.snapshot();
            f.run(&["--project", s(&project)], 0);
            f.run(&["--project", s(&project), "--check"], 0);
            assert_eq!(before, f.snapshot());
        }
    }
}

#[test]
fn project_state_conflicts_refused_before_any_writes() {
    for directory in [false, true] {
        for other in [".chaldea", ".calidea"] {
            let f = Fixture::new();
            let source = f.project.join(".caldea");
            if directory {
                mkdir(source);
            } else {
                write(source, "opaque");
            }
            mkdir(f.project.join(other));
            f.preflight_refused();
            assert!(!f.skills.exists() && !f.project.join(".caldea-backup").exists());
        }
    }
}

#[test]
fn state_symlinks_and_overlapping_skill_roots_are_refused() {
    let f = Fixture::new();
    let outside = f.root.join("outside");
    let payload = outside.join("private");
    write(&payload, "private data");
    let source = f.project.join(".caldea");
    symlink(&outside, &source);
    f.preflight_refused();
    remove_dir_link(&source);
    let nested = source.join("nested");
    symlink(&payload, &nested);
    f.preflight_refused();
    unlink(nested);
    for name in [".chaldea", ".caldea-backup"] {
        let link = f.project.join(name);
        symlink(&outside, &link);
        f.preflight_refused();
        remove_dir_link(&link);
    }
    for name in [".caldea", ".chaldea", ".caldea-backup"] {
        for path in [f.project.join(name), f.project.join(name).join("skills")] {
            f.refused(package(), &["--skills-dir", s(&path)]);
        }
    }
    assert_eq!(read(payload), b"private data");
}

#[cfg(unix)]
#[test]
fn special_state_nodes_are_refused() {
    use std::os::unix::ffi::OsStrExt;
    let f = Fixture::new();
    let source = f.project.join(".caldea");
    mkdir(&source);
    let pipe = std::ffi::CString::new(source.join("pipe").as_os_str().as_bytes()).unwrap();
    // SAFETY: pipe is a NUL-terminated path in the private temporary fixture.
    assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
    for extra in [&[][..], &["--check"]] {
        assert!(f.run(extra, 2).1.contains("Unsupported state file type"));
        assert!(
            !f.skills.exists() && !f.agents.exists() && !f.project.join(".caldea-backup").exists()
        );
    }
}

#[test]
fn legacy_state_backup_names_are_not_discovered() {
    let f = Fixture::new();
    for name in [
        ".caldea-backup",
        ".caldea-backup.1",
        ".calidea-backup",
        ".caldea.bak-old",
        ".caldea.json",
        ".calidea-state.json",
    ] {
        write(
            f.project.join(name),
            "opaque historical state or unrelated metadata",
        );
    }
    let files = f.snapshot();
    f.install();
    f.check(0);
    assert!(!f.project.join(".chaldea").exists());
    for (path, (data, _, _)) in files {
        assert_eq!(read(path), data);
    }
}

#[test]
fn native_state_only_preserves_agents_skills_and_never_resolves_home() {
    let f = Fixture::new();
    let agents = format!("custom prefix\n{START}\nChaldea version: 0.4.0\nNative /chal:run from approved plugin root.\n{END}\ncustom suffix\n");
    write(&f.agents, &agents);
    let custom = f.skills.join("user-owned.txt");
    write(&custom, "leave every skill root untouched");
    let data = b"\x00\xff native state\r\n";
    write(f.project.join(".caldea/opaque"), data);
    with_hook(
        |event| {
            assert!(
                !matches!(event, Event::Home),
                "state-only must not resolve home"
            );
            Ok(())
        },
        || {
            let before = f.snapshot();
            f.run(&[ONLY, "--check", "--skills-dir", s(&f.skills)], 1);
            assert_eq!(before, f.snapshot());
            f.run(
                &[ONLY, "--skills-dir", s(&f.skills), "--target", "claude"],
                0,
            );
            assert_eq!(text(&f.agents), agents);
            assert_eq!(read(&custom), b"leave every skill root untouched");
            assert_eq!(children(&f.skills), [custom]);
            assert_eq!(read(f.project.join(".chaldea/opaque")), data);
            assert_eq!(read(f.project.join(".caldea-backup/opaque")), data);
            let before = f.snapshot();
            f.run(&[ONLY], 0);
            f.run(&[ONLY, "--check"], 0);
            assert_eq!(before, f.snapshot());
            assert!(backups(&f.agents).is_empty());
        },
    );
}

#[test]
fn state_only_without_agents_or_state_creates_nothing() {
    let f = Fixture::new();
    let before = f.snapshot();
    f.run(&[ONLY, "--check"], 0);
    f.run(&[ONLY], 0);
    assert_eq!(before, f.snapshot());
    assert!(!f.agents.exists() && !f.skills.exists());
    f.run(&[ONLY, "--skills-dir", s(&f.skills)], 0);
    assert!(!f.agents.exists() && !f.skills.exists());
}

#[test]
fn state_only_migrates_regular_file_without_creating_agents_or_skills() {
    let f = Fixture::new();
    let payload = b"\x00opaque file\r\n";
    write(f.project.join(".calidea"), payload);
    f.run(&[ONLY, "--check"], 1);
    f.run(&[ONLY], 0);
    assert_eq!(read(f.project.join(".chaldea")), payload);
    assert_eq!(read(f.project.join(".calidea-backup")), payload);
    assert!(!f.skills.exists() && !f.agents.exists());
}

#[test]
fn state_only_conflicts_and_newer_declarations_never_write() {
    let f = Fixture::new();
    write(f.project.join(".caldea"), "original state");
    for declaration in [
        format!("{START}\nChaldea version: {FUTURE}\n{END}"),
        format!("{OLD_START}\nCaldea version: {FUTURE}\n{OLD_END}"),
        format!("{START}\nChaldea version: invalid\n{END}"),
        format!("{START}\n{OLD_END}"),
    ] {
        write(&f.agents, declaration);
        f.refused(package(), &[ONLY]);
    }
    unlink(&f.agents);
    for name in [".chaldea", ".calidea"] {
        let path = f.project.join(name);
        mkdir(&path);
        f.refused(package(), &[ONLY]);
        fs::remove_dir(path).unwrap();
    }
    assert!(!f.skills.exists() && !f.project.join(".caldea-backup").exists());
}

#[test]
fn state_only_reuses_rollback_and_preserves_existing_backups() {
    let f = Fixture::new();
    let source = f.project.join(".caldea/opaque");
    let payload = b"\x00\xff rollback state\r\n";
    write(&source, payload);
    let occupied = f.project.join(".caldea-backup");
    write(&occupied, "old backup must remain");
    write(&f.agents, "user native instructions; no portable routing");
    let err = f.invoke(package(), &[ONLY], 2, true).1;
    assert!(err.contains("injected state-only post-migration failure"));
    assert_eq!(read(source), payload);
    assert!(!f.project.join(".chaldea").exists());
    assert_eq!(read(f.project.join(".caldea-backup.1/opaque")), payload);
    assert_eq!(read(occupied), b"old backup must remain");
    assert_eq!(
        read(&f.agents),
        b"user native instructions; no portable routing"
    );
    assert!(!f.skills.exists());
    f.no_locks();
}

#[test]
fn state_only_obeys_project_locks_but_does_not_inspect_skill_locks() {
    let f = Fixture::new();
    for name in LOCKS {
        let lock = f.project.join(name);
        mkdir(&lock);
        f.refused(package(), &[ONLY]);
        fs::remove_dir(lock).unwrap();
    }
    let lock = f.skills.join(LOCKS[0]);
    mkdir(&lock);
    f.run(&[ONLY, "--skills-dir", s(&f.skills)], 0);
    assert!(lock.is_dir());
}

fn set_modified(path: &Path, when: SystemTime) {
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(when)
        .unwrap();
}

#[test]
fn state_backup_metadata_differences_do_not_change_payload_equivalence() {
    for directory in [false, true] {
        let f = Fixture::new();
        let file = move |root: &Path| {
            if directory {
                root.join("opaque")
            } else {
                root.to_owned()
            }
        };
        let source = file(&f.project.join(".caldea"));
        let payload = b"\x00\xff exact backup bytes\r\n";
        write(&source, payload);
        let original = mtime(&source);
        with_hook(
            move |event| {
                if let Event::Backup(_, destination) = event {
                    set_modified(&file(destination), original - Duration::from_secs(2));
                }
                Ok(())
            },
            || {
                f.run(&[ONLY], 0);
            },
        );
        let moved = file(&f.project.join(".chaldea"));
        let copied = file(&f.project.join(".caldea-backup"));
        assert_eq!(read(&moved), payload);
        assert_eq!(read(&copied), payload);
        assert_eq!(mtime(&moved), original);
        assert_ne!(mtime(&copied), original);
    }
}

#[test]
fn state_backup_payload_corruption_or_source_changes_are_refused() {
    for fault in [
        "backup-bytes",
        "backup-structure",
        "source-bytes",
        "source-metadata",
    ] {
        let f = Fixture::new();
        let source = f.project.join(".caldea/opaque");
        let payload = b"original source bytes\r\n";
        write(&source, payload);
        let original = mtime(&source);
        with_hook(
            move |event| {
                if let Event::Backup(root, backup) = event {
                    let path = root.join("opaque");
                    match fault {
                        "backup-bytes" => write(backup.join("opaque"), "corrupted backup bytes"),
                        "backup-structure" => {
                            write(backup.join("unexpected-node"), "not present in source")
                        }
                        "source-bytes" => {
                            write(&path, "concurrent source bytes");
                            set_modified(&path, original);
                        }
                        "source-metadata" => set_modified(&path, original - Duration::from_secs(2)),
                        _ => unreachable!(),
                    }
                }
                Ok(())
            },
            || {
                let err = f.run(&[ONLY], 2).1;
                let expected = if fault.starts_with("backup") {
                    "State backup structure or bytes differ"
                } else {
                    "State changed while backing up"
                };
                assert!(err.contains(expected), "{err}");
            },
        );
        assert!(!f.project.join(".chaldea").exists() && !f.skills.exists() && !f.agents.exists());
        if fault == "source-bytes" {
            assert_eq!(read(&source), b"concurrent source bytes");
        } else {
            assert_eq!(read(&source), payload);
        }
        if fault == "source-metadata" {
            assert_ne!(mtime(&source), original);
        }
        assert!(f.project.join(".caldea-backup").exists());
        f.no_locks();
    }
}

fn race_move(rollback: bool) {
    let f = Fixture::new();
    let source = f.project.join(".caldea");
    let destination = f.project.join(".chaldea");
    let payload: &[u8] = b"original legacy state";
    write(&source, payload);
    with_hook(
        move |event| {
            if let Event::BeforeMove(to) = event {
                if to.ends_with(if rollback { ".caldea" } else { ".chaldea" }) {
                    // Occupy the destination after the final inspection, immediately before the real syscall.
                    fs::File::create_new(to)?.write_all(CONCURRENT)?;
                }
            }
            Ok(())
        },
        || {
            let err = f.invoke(package(), &[ONLY], 2, rollback).1;
            assert!(err.contains("Atomic no-replace state move failed"), "{err}");
            assert_eq!(err.contains("ROLLBACK_FAILED"), rollback);
        },
    );
    assert_eq!(read(&source), if rollback { CONCURRENT } else { payload });
    assert_eq!(
        read(destination),
        if rollback { payload } else { CONCURRENT }
    );
    assert_eq!(read(f.project.join(".caldea-backup")), payload);
    assert!(!f.skills.exists() && !f.agents.exists());
    f.no_locks();
}

#[test]
fn atomic_state_move_preserves_concurrent_destination_and_legacy_histories() {
    race_move(false);
}

#[test]
fn atomic_rollback_preserves_concurrent_original_name_and_migrated_history() {
    race_move(true);
}

#[test]
fn unsupported_atomic_move_platform_fails_without_overwriting_state() {
    let f = Fixture::new();
    let source = f.project.join(".caldea");
    write(&source, "legacy source bytes");
    with_hook(
        |event| {
            if let Event::BeforeMove(_) = event {
                return Err(fsops::unsupported_move().into());
            }
            Ok(())
        },
        || {
            assert!(f.run(&[ONLY], 2).1.contains("unavailable on this platform"));
        },
    );
    assert_eq!(read(source), b"legacy source bytes");
    assert_eq!(
        read(f.project.join(".caldea-backup")),
        b"legacy source bytes"
    );
    assert!(!f.project.join(".chaldea").exists());
}

#[test]
fn redirecting_reparse_points_rejected_before_descendant_inspection() {
    let f = Fixture::new();
    let source = f.project.join(".caldea");
    let nested = source.join("nested");
    write(nested.join("opaque"), "private fixture");
    for (path, tag) in [
        (&source, 0xa0000003),
        (&nested, 0xa0000003),
        (&f.project, 0xa0000003),
        (&source, 0),
    ] {
        let path = path.clone();
        with_hook(
            move |event| {
                if let Event::Inspect(node, value) = event {
                    if node == path {
                        *value = Some(tag);
                    } else {
                        assert!(
                            !node.starts_with(&path),
                            "inspected a descendant of a redirect"
                        );
                    }
                }
                Ok(())
            },
            || {
                f.refused(package(), &[ONLY]);
                assert!(
                    !f.project.join(".caldea-backup").exists()
                        && !f.project.join(".chaldea").exists()
                );
            },
        );
    }
}

#[cfg(windows)]
#[test]
fn actual_windows_root_and_nested_junctions_refused_before_backups() {
    let f = Fixture::new();
    let outside = f.root.join("outside-fixture");
    let marker = outside.join("public-marker.txt");
    write(&marker, "outside approved project; do not copy");
    for nested in [false, true] {
        let source = f.project.join(".caldea");
        let junction = if nested {
            mkdir(&source);
            source.join("nested")
        } else {
            source.clone()
        };
        junction_to(&outside, &junction);
        for extra in [&[][..], &["--check"], &[ONLY], &[ONLY, "--check"]] {
            assert!(f.run(extra, 2).1.contains("redirecting reparse-point"));
            assert!(
                !f.project.join(".caldea-backup").exists() && !f.project.join(".chaldea").exists()
            );
            assert!(!f.skills.exists() && !f.agents.exists());
        }
        assert_eq!(read(&marker), b"outside approved project; do not copy");
        fs::remove_dir(junction).unwrap();
        if nested {
            fs::remove_dir(source).unwrap();
        }
    }
}
