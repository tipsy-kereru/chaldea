use super::*;
use crate::package::{RECEIPT, RUNTIME};
use sha2::{Digest, Sha256};

const BINARY: &[u8] = b"\x00packaged engine\xff\r\n";
const OLD: &[u8] = b"earlier engine";

fn receipt(version: &str, bytes: &[u8]) -> String {
    format!("{version} {:x}\n", Sha256::digest(bytes))
}

fn setup() -> (Fixture, PathBuf, PathBuf) {
    let f = Fixture::new();
    let pkg = f.package_copy("source");
    let dir = f.root.join("trusted bin");
    mkdir(&dir);
    write(pkg.join("bin").join(RUNTIME), BINARY);
    write(pkg.join("bin").join(RECEIPT), receipt(&VERSION, BINARY));
    (f, pkg, dir)
}

#[test]
fn opt_in_checks_and_installs_the_pair_once_under_both_locks() {
    let (f, pkg, dir) = setup();
    let binary = dir.join(RUNTIME);
    let marker = dir.join(RECEIPT);
    let args = ["--runtime-dir", s(&dir)];
    let check = [args[0], args[1], "--check"];
    f.invoke(&pkg, &[], 0, false);
    assert!(children(&dir).is_empty());
    let before = f.snapshot();
    let out = f.invoke(&pkg, &check, 1, false).0;
    assert!(out.contains(s(&binary)) && out.contains(s(&marker)));
    assert_eq!(before, f.snapshot());
    let root = dir.clone();
    with_hook(
        move |event| {
            if matches!(event, Event::LockedPlan) {
                for name in LOCKS {
                    assert!(root.join(name).is_dir());
                }
            }
            Ok(())
        },
        || {
            f.invoke(&pkg, &args, 0, false);
        },
    );
    assert_eq!(read(&binary), BINARY);
    assert_eq!(text(&marker), receipt(&VERSION, BINARY));
    assert_eq!(children(&dir).len(), 2);
    let after = f.snapshot();
    f.invoke(&pkg, &check, 0, false);
    assert!(f.invoke(&pkg, &args, 0, false).0.starts_with("UNCHANGED:"));
    assert_eq!(after, f.snapshot());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(mode(&binary).mode() & 0o7777, 0o755);
        restrict(&binary);
        f.invoke(&pkg, &check, 1, false);
        assert_eq!(mode(&binary).mode() & 0o7777, 0o640);
        f.invoke(&pkg, &args, 0, false);
        assert_eq!(mode(&binary).mode() & 0o7777, 0o755);
        assert!(backups(&marker).is_empty());
    }
}

#[test]
fn source_receipt_requires_exact_version_lowercase_hash_and_lf() {
    let (f, pkg, dir) = setup();
    let args = ["--runtime-dir", s(&dir)];
    let proof = pkg.join("bin").join(RECEIPT);
    let valid = receipt(&VERSION, BINARY);
    for invalid in [
        receipt("0.1.0", BINARY),
        receipt(&VERSION, OLD),
        valid.to_ascii_uppercase(),
        valid.trim_end().to_owned(),
        valid.replace('\n', "\r\n"),
        valid.replace(' ', "  "),
    ] {
        write(&proof, invalid);
        f.refused(&pkg, &args);
    }
    unlink(&proof);
    f.refused(&pkg, &args);
    write(proof, valid);
    unlink(pkg.join("bin").join(RUNTIME));
    f.refused(&pkg, &args);
    f.invoke(&pkg, &[], 0, false);
    assert!(children(&dir).is_empty());
}

#[test]
fn unowned_incomplete_modified_and_newer_pairs_block_the_whole_install() {
    let (f, pkg, dir) = setup();
    let args = ["--runtime-dir", s(&dir)];
    let binary = dir.join(RUNTIME);
    let marker = dir.join(RECEIPT);
    write(&binary, BINARY);
    f.refused(&pkg, &args);
    for proof in [
        receipt(FUTURE, BINARY),
        receipt("0.01.0", BINARY),
        receipt("0.1.0", OLD),
    ] {
        write(&marker, proof);
        f.refused(&pkg, &args);
    }
    unlink(&binary);
    f.refused(&pkg, &args);
    unlink(marker);
    for name in LOCKS {
        mkdir(dir.join(name));
        f.refused(&pkg, &args);
        fs::remove_dir(dir.join(name)).unwrap();
    }
    assert!(!f.agents.exists() && !f.skills.exists());
}

#[test]
fn runtime_directory_must_be_existing_absolute_and_separate() {
    let (f, pkg, dir) = setup();
    let arg = "--runtime-dir";
    f.refused(&pkg, &[arg, "relative"]);
    f.refused(&pkg, &[arg, s(&dir), "--project-state-only"]);
    let missing = dir.join("absent");
    f.refused(&pkg, &[arg, s(&missing)]);
    assert!(!missing.exists());
    let child = f.project.join("local-bin");
    mkdir(&child);
    mkdir(&f.skills);
    for bad in [
        &f.root,
        &f.project,
        &child,
        &f.skills,
        &pkg.join("bin"),
        &dir.join("../trusted bin"),
    ] {
        f.refused(&pkg, &[arg, s(bad)]);
    }
    let nested = dir.join("missing-skills");
    f.refused(&pkg, &[arg, s(&dir), "--skills-dir", s(&nested)]);
    assert!(!nested.exists());
    let args = [arg, s(&dir), "--legacy-python-root", s(&dir)];
    assert!(f.invoke(&pkg, &args, 2, false).1.contains("must be separate"));
}

#[test]
fn redirects_in_source_and_destination_are_refused() {
    let (f, pkg, dir) = setup();
    let link = f.root.join("alias");
    symlink(&dir, &link);
    f.refused(&pkg, &["--runtime-dir", s(&link)]);
    remove_dir_link(&link);
    let args = ["--runtime-dir", s(&dir)];
    f.invoke(&pkg, &args, 0, false);
    let saved = f.root.join("redirected");
    for root in [dir.clone(), pkg.join("bin")] {
        for name in [RUNTIME, RECEIPT] {
            let path = root.join(name);
            fs::rename(&path, &saved).unwrap();
            symlink(&saved, &path);
            f.refused(&pkg, &args);
            unlink(&path);
            fs::rename(&saved, &path).unwrap();
        }
    }
}

#[test]
fn owned_upgrade_backs_up_both_files_and_receipt_failure_restores_old_mode() {
    for fail in [false, true] {
        let (f, pkg, dir) = setup();
        let args = ["--runtime-dir", s(&dir)];
        let binary = dir.join(RUNTIME);
        let marker = dir.join(RECEIPT);
        let proof = receipt("0.1.0", OLD);
        write(&binary, OLD);
        write(&marker, &proof);
        let prior_mode = restrict(&binary);
        with_hook(
            move |event| {
                if fail && matches!(event, Event::Replace(path) if path.ends_with(RECEIPT)) {
                    bail!("receipt publication failed");
                }
                Ok(())
            },
            || {
                f.invoke(&pkg, &args, if fail { 2 } else { 0 }, false);
            },
        );
        assert_eq!(backups(&binary), [OLD]);
        assert_eq!(backups(&marker), [proof.as_bytes()]);
        if fail {
            assert_eq!(read(&binary), OLD);
            assert_eq!(mode(&binary), prior_mode);
            assert_eq!(text(&marker), proof);
            assert!(!f.agents.exists() && !f.skill.exists());
        } else {
            assert_eq!(read(&binary), BINARY);
            assert_eq!(text(&marker), receipt(&VERSION, BINARY));
        }
        f.no_locks();
        for name in LOCKS {
            assert!(!dir.join(name).exists());
        }
    }
}

#[test]
fn concurrent_binary_edit_during_staging_is_preserved() {
    let (f, pkg, dir) = setup();
    let binary = dir.join(RUNTIME);
    let marker = dir.join(RECEIPT);
    write(&binary, OLD);
    write(&marker, receipt("0.1.0", OLD));
    with_hook(
        |event| {
            if let Event::Replace(path) = event {
                if path.ends_with(RUNTIME) {
                    write(path, b"concurrent edit");
                }
            }
            Ok(())
        },
        || {
            f.invoke(&pkg, &["--runtime-dir", s(&dir)], 2, false);
        },
    );
    assert_eq!(read(&binary), b"concurrent edit");
    assert_eq!(text(&marker), receipt("0.1.0", OLD));
    assert!(!f.agents.exists() && !f.skill.exists());
}
