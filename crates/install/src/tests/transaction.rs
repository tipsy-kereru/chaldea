use super::*;

fn fail_agents(f: &Fixture) {
    with_hook(
        |event| {
            if matches!(event, Event::Replace(path) if path.ends_with("AGENTS.md")) {
                bail!("injected AGENTS replacement failure");
            }
            Ok(())
        },
        || {
            assert!(f
                .run(&[], 2)
                .1
                .contains("injected AGENTS replacement failure"));
        },
    );
}

#[test]
fn removed_and_replaced_files_rollback_after_late_write_failure() {
    let f = Fixture::new();
    let previous = f.seed_legacy();
    let agents = b"user AGENTS\r\nexact previous bytes";
    write(&f.agents, agents);
    let state = f.project.join(".caldea/opaque.bin");
    let data = b"\x00\xff\r\n.calidea must stay literal";
    write(&state, data);
    fail_agents(&f);
    for (path, bytes) in previous {
        assert_eq!(read(&path), bytes);
        assert_eq!(backups(&path), [bytes]);
    }
    assert_eq!(read(&f.agents), agents);
    assert!(!f.skill.exists() && !f.skills.join("chal-respond/SKILL.md").exists());
    assert!(!f.project.join(".chaldea").exists());
    assert_eq!(read(state), data);
    assert_eq!(read(f.project.join(".caldea-backup/opaque.bin")), data);
    f.no_locks();
}

#[test]
fn apply_preserves_agents_created_or_edited_during_staging() {
    for existing in [false, true] {
        let f = Fixture::new();
        if existing {
            write(&f.agents, "original rules");
        }
        with_hook(
            |event| {
                if let Event::Replace(path) = event {
                    if path.ends_with("AGENTS.md") {
                        write(path, "concurrent rules");
                    }
                }
                Ok(())
            },
            || {
                let err = f.run(&[], 2).1;
                assert!(err.contains("File changed after preflight") && err.contains(s(&f.agents)));
            },
        );
        assert_eq!(read(&f.agents), b"concurrent rules");
        if existing {
            assert_eq!(backups(&f.agents), ["original rules".as_bytes()]);
        } else {
            assert!(backups(&f.agents).is_empty());
        }
        assert!(!f.skill.exists() && !f.license.exists());
        f.no_locks();
    }
}

fn assert_rollback_skipped(err: &str, path: &Path) {
    assert!(
        err.lines()
            .filter_map(|line| line.strip_prefix("ROLLBACK_SKIPPED: concurrent change: "))
            .any(|reported| Path::new(reported) == path),
        "{err}"
    );
}

#[test]
fn rollback_preserves_recreated_legacy_and_edited_skill_during_staging() {
    let f = Fixture::new();
    let obsolete = f.skills.join("milestone-loop").join("SKILL.md");
    let original = legacy("milestone-loop", "0.4.0", OLD_OWNER);
    write(&obsolete, &original);
    write(&f.skill, legacy("chal-run", "0.4.0", OWNER));
    let restoring = std::cell::Cell::new(false);
    with_hook(
        move |event| {
            if let Event::Replace(path) = event {
                if path.ends_with("AGENTS.md") {
                    restoring.set(true);
                    bail!("late failure");
                }
                if restoring.get()
                    && (path.ends_with("milestone-loop/SKILL.md")
                        || path.ends_with("chal-run/SKILL.md"))
                {
                    write(path, "concurrent skill");
                }
            }
            Ok(())
        },
        || {
            let err = f.run(&[], 2).1;
            assert!(err.contains("late failure"), "{err}");
            for path in [&obsolete, &f.skill] {
                assert_rollback_skipped(&err, path);
                assert_eq!(read(path), b"concurrent skill");
            }
        },
    );
    assert_eq!(backups(&obsolete), [original]);
    assert!(!f.license.exists() && !f.agents.exists());
    f.no_locks();
}

#[test]
fn apply_and_rollback_recheck_before_removing_files() {
    let f = Fixture::new();
    let obsolete = f.skills.join("milestone-loop").join("SKILL.md");
    let original = legacy("milestone-loop", "0.4.0", OLD_OWNER);
    write(&obsolete, &original);
    with_hook(
        |event| {
            if let Event::Remove(path) = event {
                if path.ends_with("milestone-loop/SKILL.md") || path.ends_with("chal-run/SKILL.md")
                {
                    write(path, "concurrent edit");
                }
            }
            Ok(())
        },
        || {
            let err = f.run(&[], 2).1;
            assert!(
                err.contains("File changed after preflight") && err.contains(s(&obsolete)),
                "{err}"
            );
            assert_rollback_skipped(&err, &f.skill);
        },
    );
    assert_eq!(read(&obsolete), b"concurrent edit");
    assert_eq!(backups(&obsolete), [original]);
    assert_eq!(read(&f.skill), b"concurrent edit");
    assert!(!f.license.exists() && !f.agents.exists());
    f.no_locks();
}

#[test]
fn parent_becoming_a_redirect_after_staging_blocks_publication() {
    let f = Fixture::new();
    let redirected = std::cell::Cell::new(false);
    with_hook(
        move |event| {
            match event {
                Event::Replace(path) if path.ends_with("chal-run/SKILL.md") => redirected.set(true),
                Event::Inspect(node, tag) if redirected.get() && node.ends_with("chal-run") => {
                    *tag = Some(0xa0000003);
                }
                _ => {}
            }
            Ok(())
        },
        || {
            let err = f.run(&[], 2).1;
            assert!(err.contains("redirecting reparse-point") && err.contains("chal-run"));
        },
    );
    assert!(!f.skill.exists() && !f.agents.exists());
    f.no_locks();
}

#[test]
fn rollback_continues_after_concurrent_unsafe_path() {
    let f = Fixture::new();
    let previous = f.seed_legacy();
    let unsafe_path = f.skills.join("milestone-loop").join("SKILL.md");
    let untouched = f.root.join("outside").join("user-owned");
    write(&untouched, "preserve concurrent target");
    let (link, target) = (unsafe_path.clone(), untouched.clone());
    with_hook(
        move |event| {
            if matches!(event, Event::Replace(path) if path.ends_with("AGENTS.md")) {
                symlink(&target, &link);
                bail!("original final write failure");
            }
            Ok(())
        },
        || {
            let err = f.run(&[], 2).1;
            assert!(
                err.contains("original final write failure")
                    && err.contains("ROLLBACK_FAILED:")
                    && err.contains(s(&unsafe_path)),
                "{err}"
            );
        },
    );
    assert!(fs::read_link(&unsafe_path).is_ok());
    assert!(inspect(&unsafe_path)
        .unwrap_err()
        .to_string()
        .contains("redirecting reparse-point"));
    assert_eq!(read(untouched), b"preserve concurrent target");
    for (path, bytes) in previous {
        if path != unsafe_path {
            assert_eq!(read(path), bytes);
        }
    }
    assert!(
        !f.skill.exists() && !f.skills.join("chal-respond/SKILL.md").exists() && !f.agents.exists()
    );
    f.no_locks();
}

#[test]
fn rollback_preserves_concurrent_edit_and_restores_independent_replacements() {
    let f = Fixture::new();
    f.install();
    let old = legacy("chal-run", "0.4.0", OWNER);
    write(&f.skill, &old);
    write(&f.license, "previous license");
    write(&f.agents, "custom rules");
    let skill = f.skill.clone();
    with_hook(
        move |event| {
            if matches!(event, Event::Replace(path) if path.ends_with("AGENTS.md")) {
                write(&skill, "concurrent edit");
                bail!("late failure");
            }
            Ok(())
        },
        || {
            let err = f.run(&[], 2).1;
            assert!(err.contains("ROLLBACK_SKIPPED:") && err.contains("late failure"));
        },
    );
    assert_eq!(read(&f.skill), b"concurrent edit");
    assert_eq!(backups(&f.skill), [old]);
    assert_eq!(read(&f.license), b"previous license");
    assert_eq!(read(&f.agents), b"custom rules");
    f.no_locks();
}

#[test]
fn shared_root_lock_prevents_accepting_uncommitted_install() {
    let f = Fixture::new();
    let other = f.root.join("other-project");
    mkdir(&other);
    let (project, skills, other_project) = (f.project.clone(), f.skills.clone(), other.clone());
    with_hook(
        move |event| {
            if matches!(event, Event::Replace(path) if path.ends_with("AGENTS.md")) {
                for root in [&project, &skills] {
                    for name in LOCKS {
                        assert!(root.join(name).is_dir());
                    }
                }
                let args = ["--project", s(&other_project), "--skills-dir", s(&skills)];
                std::thread::scope(|scope| {
                    scope
                        .spawn(|| {
                            let error = run(
                                package(),
                                args.map(OsString::from),
                                &mut Vec::new(),
                                &mut Vec::new(),
                            )
                            .unwrap_err();
                            assert!(error.to_string().contains("Concurrent installation"));
                        })
                        .join()
                        .unwrap()
                });
                bail!("first project final write failure");
            }
            Ok(())
        },
        || {
            assert!(f
                .run(&[], 2)
                .1
                .contains("first project final write failure"));
        },
    );
    assert!(!other.join("AGENTS.md").exists());
    f.no_locks();
    f.run(&["--project", s(&other)], 0);
    f.run(&["--project", s(&other), "--check"], 0);
}

#[test]
fn regular_state_file_rolls_back_and_retains_exact_backup() {
    let f = Fixture::new();
    let source = f.project.join(".calidea");
    let payload = b"\x00opaque state file\r\n";
    write(&source, payload);
    fail_agents(&f);
    assert_eq!(read(source), payload);
    assert_eq!(read(f.project.join(".calidea-backup")), payload);
    assert!(!f.project.join(".chaldea").exists() && !f.skill.exists());
}

#[test]
fn old_and_new_install_locks_block_both_selected_roots() {
    let f = Fixture::new();
    mkdir(&f.skills);
    for root in [&f.project, &f.skills] {
        for name in LOCKS {
            let path = root.join(name);
            mkdir(&path);
            f.preflight_refused();
            fs::remove_dir(path).unwrap();
        }
    }
}
