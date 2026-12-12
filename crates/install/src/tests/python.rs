use super::*;

const ENTRY: &str = "runtime/chaldea_runtime/__main__.py";
const SCRIPT: &str = r#""""Allow invoking the runtime via `python3 -m chaldea_runtime`."""

import sys

from .cli import main

if __name__ == "__main__":
    sys.exit(main())
"#;

fn retired(f: &Fixture) -> PathBuf {
    let root = f.root.join("retired package");
    write(root.join("VERSION"), "0.12.0\n");
    write(
        root.join("skills/catalog.json"),
        read(package().join("skills/catalog.json")),
    );
    write(root.join(ENTRY), SCRIPT);
    root
}

#[test]
fn only_explicit_verified_scripts_retire_once_with_original_bytes() {
    let f = Fixture::new();
    let root = retired(&f);
    let path = root.join(ENTRY);
    let bytes = SCRIPT.replace('\n', "\r\n").into_bytes();
    write(&path, &bytes);
    let user = root.join("runtime/chaldea_runtime/custom.py");
    write(&user, b"mine");
    f.install();
    let before = f.snapshot();
    let (out, _) = f.run(&["--legacy-python-root", s(&root), "--check"], 1);
    assert!(out.contains("LEGACY_MANAGED") && out.contains("__main__.py"));
    assert_eq!(before, f.snapshot());
    f.run(&["--legacy-python-root", s(&root)], 0);
    assert!(!path.exists());
    assert_eq!(backups(&path), vec![bytes]);
    assert_eq!(read(user), b"mine");
    let after = f.snapshot();
    f.run(&["--legacy-python-root", s(&root), "--check"], 0);
    f.run(&["--legacy-python-root", s(&root)], 0);
    assert_eq!(after, f.snapshot());
}

#[test]
fn legacy_conflicts_precede_any_installation() {
    let f = Fixture::new();
    let root = retired(&f);
    let flags = ["--legacy-python-root", s(&root)];
    f.refused(package(), &["--project-state-only", flags[0], flags[1]]);
    f.refused(package(), &[flags[0], s(&f.project)]);
    for (file, data) in [
        ("scripts/verify.py", "local edits"),
        ("VERSION", "1.0.0"),
        ("skills/catalog.json", "{}"),
        (".chaldea-install.lock", "busy"),
    ] {
        let path = root.join(file);
        let old = fs::read(&path).ok();
        write(&path, data);
        f.refused(package(), &flags);
        if let Some(bytes) = old {
            write(path, bytes);
        } else {
            fs::remove_file(path).unwrap();
        }
    }
    let entry = root.join(ENTRY);
    with_hook(
        move |event| {
            if let Event::Inspect(path, tag) = event {
                if path == entry {
                    *tag = Some(0xa000000c);
                }
            }
            Ok(())
        },
        || f.refused(package(), &flags),
    );
}

#[test]
fn late_script_edit_is_preserved_and_portable_update_rolls_back() {
    let f = Fixture::new();
    let root = retired(&f);
    let path = root.join(ENTRY);
    with_hook(
        |event| {
            if let Event::Remove(path) = event {
                if path.ends_with(ENTRY) {
                    write(path, b"edited during update");
                }
            }
            Ok(())
        },
        || {
            f.run(&["--legacy-python-root", s(&root)], 2);
        },
    );
    assert_eq!(read(&path), b"edited during update");
    assert_eq!(backups(&path), vec![SCRIPT.as_bytes()]);
    assert!(!f.agents.exists() && !f.skill.exists());
    f.no_locks();
}

#[test]
fn retired_package_inside_project_state_is_rejected_even_with_aliases() {
    let f = Fixture::new();
    let nested = f.project.join(".chaldea/old");
    mkdir(nested.parent().unwrap());
    fs::rename(retired(&f), &nested).unwrap();
    let alias = f.root.join("한글 PROJECT/.chaldea/old");
    for root in [&nested, &alias] {
        if root.exists() {
            assert!(fsops::contains_directory(&f.project, root).unwrap());
            f.refused(package(), &["--legacy-python-root", s(root)]);
        }
    }
}

#[test]
fn replacement_at_exclusive_move_is_restored_without_clobbering() {
    let f = Fixture::new();
    let root = retired(&f);
    let path = root.join(ENTRY);
    let victim = path.clone();
    with_hook(
        move |event| {
            if let Event::BeforeMove(to) = event {
                if to
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("__main__.py.bak-")
                {
                    fs::remove_file(&victim)?;
                    write(&victim, b"user replacement");
                }
            }
            Ok(())
        },
        || {
            let err = f.run(&["--legacy-python-root", s(&root)], 2).1;
            assert!(err.contains("changed after preflight"), "{err}");
        },
    );
    assert_eq!(read(path), b"user replacement");
    assert!(!f.agents.exists() && !f.skill.exists());
}

#[test]
fn parent_traversal_cannot_select_a_different_retired_package() {
    let f = Fixture::new();
    let old = retired(&f);
    let target = f.root.join("elsewhere/sub");
    mkdir(&target);
    let link = f.root.join("link");
    symlink(&target, &link);
    let ambiguous = link.join("../retired package");
    f.refused(package(), &["--legacy-python-root", s(&ambiguous)]);
    assert_eq!(read(old.join(ENTRY)), SCRIPT.as_bytes());
    remove_dir_link(&link);
}

#[test]
fn redirected_parent_at_move_never_retires_an_external_file() {
    let f = Fixture::new();
    let old = retired(&f);
    let parent = old.join("runtime/chaldea_runtime");
    let saved = old.join("saved");
    let outside = f.root.join("outside");
    write(outside.join("__main__.py"), b"external user file");
    let (dir, original, external) = (parent.clone(), saved.clone(), outside.clone());
    with_hook(
        move |event| {
            if let Event::BeforeMove(to) = event {
                if to.parent() == Some(dir.as_path()) {
                    // Windows denies the rename while pinned; Unix must reject the redirect.
                    fs::rename(&dir, &original)?;
                    symlink(&external, &dir);
                }
            }
            Ok(())
        },
        || {
            f.run(&["--legacy-python-root", s(&old)], 2);
        },
    );
    if saved.exists() {
        remove_dir_link(&parent);
        fs::rename(saved, &parent).unwrap();
    }
    assert_eq!(read(old.join(ENTRY)), SCRIPT.as_bytes());
    assert_eq!(read(outside.join("__main__.py")), b"external user file");
    assert_eq!(children(&outside).len(), 1);
    assert!(!f.agents.exists());
}

#[test]
fn swapped_root_cannot_redirect_retirement_rollback_or_unlock() {
    for after_move in [false, true] {
        let f = Fixture::new();
        let old = retired(&f);
        let saved = f.root.join("saved");
        let other = f.root.join("other");
        write(other.join(ENTRY), SCRIPT);
        for name in LOCKS {
            mkdir(&other.join(name));
        }
        let (root, original, replacement) = (old.clone(), saved.clone(), other.clone());
        with_hook(
            move |event| {
                if matches!(
                    (after_move, event),
                    (false, Event::LockedPlan) | (true, Event::AfterRetirement)
                ) {
                    // Pinned Windows handles deny the rename; Unix rollback must use the original fd.
                    fs::rename(&root, &original)?;
                    fs::rename(&replacement, &root)?;
                }
                Ok(())
            },
            || {
                f.run(&["--legacy-python-root", s(&old)], 2);
            },
        );
        let (original, replacement) = if saved.exists() {
            (saved, old)
        } else {
            (old, other)
        };
        assert_eq!(read(original.join(ENTRY)), SCRIPT.as_bytes());
        assert_eq!(read(replacement.join(ENTRY)), SCRIPT.as_bytes());
        for name in LOCKS {
            assert!(!original.join(name).exists());
            assert!(replacement.join(name).is_dir());
        }
        assert!(!f.agents.exists() && !f.skill.exists());
    }
}
