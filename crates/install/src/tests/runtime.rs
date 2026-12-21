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
    assert_eq!(
        read(dir.join("chaldea-runtime.LICENSE")),
        read(pkg.join("LICENSE"))
    );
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
fn standalone_bin_ignores_unrelated_siblings_but_preserves_managed_cli() {
    let (f, pkg, base) = setup();
    let dir = base.join("bin");
    mkdir(&dir);
    write(base.join("packages"), "not Chaldea");
    mkdir(&base.join("engines"));
    let args = ["--runtime-dir", s(&dir)];
    f.invoke(&pkg, &args, 0, false);
    f.invoke(&pkg, &["--runtime-dir", s(&dir), "--check"], 0, false);
    write(
        dir.join(format!("chaldea{}", std::env::consts::EXE_SUFFIX)),
        b"management CLI",
    );
    f.refused(&pkg, &args);
}

#[test]
fn runtime_notice_is_checked_independently_of_a_valid_receipt() {
    let (f, pkg, dir) = setup();
    let args = ["--runtime-dir", s(&dir)];
    let path = dir.join("chaldea-runtime.LICENSE");
    f.invoke(&pkg, &args, 0, false);
    unlink(&path);
    let check = [args[0], args[1], "--check"];
    assert!(f.invoke(&pkg, &check, 1, false).0.contains(s(&path)));
    assert!(!path.exists());
    write(&path, "user license");
    f.refused(&pkg, &args);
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
    assert!(f
        .invoke(&pkg, &args, 2, false)
        .1
        .contains("must be separate"));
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
            assert!(!dir.join("chaldea-runtime.LICENSE").exists());
            assert!(!f.skills.join("chal-run/LICENSE").exists());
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

const POLICY: &str = "<!-- chaldea-harness:start -->\n\
    - coordinator: offline · coordinator · high\n\
    - worker light: offline · light · low\n\
    - worker standard: offline · standard · medium\n\
    - worker hard: offline · hard · high\n\
    - reviewer: offline · reviewer · high\n\
    - approval: auto\n\
    <!-- chaldea-harness:end -->\n";

fn workflow_config(worktree: &Path) -> Value {
    json!({
        "worktree": worktree, "budget_turns": 8, "budget_usd": 2.0,
        "budget_retries": 1, "deadline_secs": 120
    })
}

fn workflow_host(host: &Path, worktree: &Path) {
    mkdir(host.join("plans"));
    mkdir(host.join("state"));
    write(host.join("AGENTS.md"), POLICY);
    write(
        host.join("workflow.json"),
        workflow_config(worktree).to_string(),
    );
}

fn workflow() -> (Fixture, PathBuf, PathBuf, PathBuf) {
    let (f, pkg, dir) = setup();
    mkdir(f.project.join(".git"));
    let host = f.root.join("private host");
    workflow_host(&host, &f.project);
    (f, pkg, dir, host)
}

#[test]
fn workflow_binding_uses_parent_worktree_and_only_hints_in_project() {
    let (f, pkg, dir, host) = workflow();
    let local = f.project.join(".chaldea-local");
    mkdir(&local);
    let agents = local.join("AGENTS.md");
    f.invoke(&pkg, &["--project", s(&local)], 0, false);
    let skill = read(&f.skill);
    let args = [
        "--project",
        s(&local),
        "--runtime-dir",
        s(&dir),
        "--workflow-host",
        s(&host),
    ];
    let check = [&args[..], &["--check"]].concat();
    let path = handoff::binding_path(&dir, &f.project).unwrap();
    let before = f.snapshot();
    assert!(f.invoke(&pkg, &check, 1, false).0.contains(s(&path)));
    assert_eq!(before, f.snapshot());
    let original = snapshot(&host);
    let private = host.clone();
    with_hook(
        move |event| {
            if matches!(event, Event::LockedPlan) {
                for name in LOCKS {
                    assert!(!private.join(name).exists());
                }
            }
            Ok(())
        },
        || {
            f.invoke(&pkg, &args, 0, false);
        },
    );
    let installed = handoff::load(&dir, &f.project).unwrap();
    assert_eq!(
        installed.runtime_sha256,
        format!("{:x}", Sha256::digest(BINARY))
    );
    assert_eq!(snapshot(&host), original);
    assert_eq!(read(&f.skill), skill);
    assert!(!f.agents.exists());
    let block = text(&agents);
    let hint = format!(
        "Workflow engine hint (JSON path): {}.",
        serde_json::to_string(&dir.join(RUNTIME)).unwrap()
    );
    assert_eq!(block.lines().filter(|line| *line == hint).count(), 1);
    assert!(block.trim_end().len() <= 4500 && !block.contains("private host"));
    let after = f.snapshot();
    f.invoke(&pkg, &check, 0, false);
    assert!(f.invoke(&pkg, &args, 0, false).0.starts_with("UNCHANGED:"));
    assert_eq!(after, f.snapshot());
}

#[test]
fn workflow_registration_requires_the_worktree_root_before_any_writes() {
    let (f, pkg, dir, host) = workflow();
    let args = ["--runtime-dir", s(&dir), "--workflow-host", s(&host)];
    let marker = f.project.join(".git");
    fs::remove_dir(&marker).unwrap();
    f.refused(&pkg, &args);
    write(&marker, "not a Git directory");
    f.refused(&pkg, &args);
    unlink(&marker);
    mkdir(&marker);
    let sub = f.project.join("subdirectory");
    mkdir(&sub);
    workflow_host(&host, &sub);
    f.refused(&pkg, &[&args[..], &["--project", s(&sub)]].concat());
    assert!(children(&dir).is_empty());
}

#[test]
fn workflow_config_never_silently_drops_or_defaults_a_limit_or_settings_root() {
    let (f, pkg, dir, host) = workflow();
    let args = ["--runtime-dir", s(&dir), "--workflow-host", s(&host)];
    let path = host.join("workflow.json");
    let valid = workflow_config(&f.project);
    let mut missing = valid.clone();
    missing.as_object_mut().unwrap().remove("budget_retries");
    for input in [
        missing.to_string(),
        json!([f.project, 8, 2.0, 1, 120]).to_string(),
        valid.to_string().replacen('{', r#"{"budget_turns":12,"#, 1),
    ] {
        write(&path, input);
        f.refused(&pkg, &args);
    }
    for (field, value) in [
        ("deadline_secs", json!(0)),
        ("budget_turns", json!(-1)),
        ("budget_retries", json!(-1)),
        ("budget_usd", json!(0)),
        ("budget_retry", json!(1)),
        ("settings_global", Value::Null),
        ("settings_host", json!(dir)),
    ] {
        let mut invalid = valid.clone();
        invalid[field] = value;
        write(&path, invalid.to_string());
        f.refused(&pkg, &args);
    }
}

#[test]
fn workflow_requires_matching_private_roots_and_external_approval() {
    let (f, pkg, dir, host) = workflow();
    let args = ["--runtime-dir", s(&dir), "--workflow-host", s(&host)];
    f.refused(&pkg, &args[2..]);
    f.refused(
        &pkg,
        &["--runtime-dir", s(&dir), "--workflow-host", "relative"],
    );
    let alias = f.root.join("alias");
    symlink(&host, &alias);
    f.refused(
        &pkg,
        &["--runtime-dir", s(&dir), "--workflow-host", s(&alias)],
    );
    remove_dir_link(&alias);

    let local = f.project.join(".chaldea-local");
    let nested = f.project.join("bin");
    mkdir(&local);
    mkdir(&nested);
    f.refused(
        &pkg,
        &[
            "--project",
            s(&local),
            "--runtime-dir",
            s(&nested),
            "--workflow-host",
            s(&host),
        ],
    );
    let overlap = host.join("skills");
    f.refused(&pkg, &[&args[..], &["--skills-dir", s(&overlap)]].concat());
    assert!(!overlap.exists());
    let settings = f.root.join("settings");
    mkdir(&settings);
    let mut config = workflow_config(&f.project);
    config["settings_global"] = json!(settings);
    config["settings_host"] = json!(dir);
    write(host.join("workflow.json"), config.to_string());
    f.refused(&pkg, &args);
    workflow_host(&host, &local);
    f.refused(&pkg, &args);
    workflow_host(&host, &f.project);
    write(&f.agents, POLICY);
    write(host.join("AGENTS.md"), POLICY.replace("auto", "ask"));
    f.refused(&pkg, &args);
}

#[test]
fn workflow_receipt_rejects_corruption_foreign_roots_and_downgrades() {
    let (f, pkg, dir, host) = workflow();
    let args = ["--runtime-dir", s(&dir), "--workflow-host", s(&host)];
    f.invoke(&pkg, &args, 0, false);
    let path = handoff::binding_path(&dir, &f.project).unwrap();
    let other = f.root.join("other host");
    workflow_host(&other, &f.project);
    f.refused(
        &pkg,
        &["--runtime-dir", s(&dir), "--workflow-host", s(&other)],
    );

    let original = text(&path);
    let mut binding = handoff::decode(original.as_bytes()).unwrap();
    write(&path, b"foreign file");
    f.refused(&pkg, &args);
    write(
        &path,
        original.replace(&binding.policy_sha256, &"0".repeat(64)),
    );
    f.refused(&pkg, &args);
    let wrong = f.root.join("wrong root");
    mkdir(&wrong);
    binding.config.worktree = wrong;
    write(&path, handoff::encode(&binding).unwrap());
    f.refused(&pkg, &args);
    let mut binding = handoff::decode(original.as_bytes()).unwrap();
    binding.version = FUTURE.to_owned();
    write(&path, handoff::encode(&binding).unwrap());
    f.refused(&pkg, &args);
}

#[test]
fn workflow_rejects_hardlinked_runtime_and_receipts_before_installing() {
    let (f, pkg, dir, host) = workflow();
    let args = ["--runtime-dir", s(&dir), "--workflow-host", s(&host)];
    f.invoke(&pkg, &args, 0, false);
    let alias = f.root.join("other link");
    for path in [
        dir.join(RUNTIME),
        dir.join(RECEIPT),
        handoff::binding_path(&dir, &f.project).unwrap(),
    ] {
        fs::hard_link(path, &alias).unwrap();
        f.refused(&pkg, &args);
        unlink(&alias);
    }
}

#[test]
fn workflow_config_and_policy_drift_require_explicit_install_with_backups() {
    let (f, pkg, dir, host) = workflow();
    let args = ["--runtime-dir", s(&dir), "--workflow-host", s(&host)];
    let path = handoff::binding_path(&dir, &f.project).unwrap();
    f.invoke(&pkg, &args, 0, false);
    for policy in [false, true] {
        let old = read(&path);
        if policy {
            write(host.join("AGENTS.md"), POLICY.replace("offline", "changed"));
        } else {
            let mut config = workflow_config(&f.project);
            config["budget_turns"] = json!(13);
            write(host.join("workflow.json"), config.to_string());
        }
        let before = f.snapshot();
        let check = [&args[..], &["--check"]].concat();
        assert!(f.invoke(&pkg, &check, 1, false).0.contains(s(&path)));
        assert_eq!(before, f.snapshot());
        f.invoke(&pkg, &args, 0, false);
        assert!(backups(&path).contains(&old));
        let installed = handoff::load(&dir, &f.project).unwrap();
        assert_eq!(installed.config.budget_turns, 13);
        f.invoke(&pkg, &check, 0, false);
    }
    assert!(backups(&dir.join(RUNTIME)).is_empty());
}

#[test]
fn workflow_changes_between_preflight_and_locked_plan_are_not_adopted() {
    let (f, pkg, dir, host) = workflow();
    let lock = dir.join(LOCKS[0]);
    let version = pkg.join("VERSION");
    let config = host.join("workflow.json");
    let mut changed = workflow_config(&f.project);
    changed["budget_turns"] = json!(13);
    with_hook(
        move |event| {
            if matches!(event, Event::Inspect(path, _) if path == version && lock.exists()) {
                write(&config, changed.to_string());
            }
            Ok(())
        },
        || {
            let args = ["--runtime-dir", s(&dir), "--workflow-host", s(&host)];
            let err = f.invoke(&pkg, &args, 2, false).1;
            assert!(err.contains("changed after preflight"), "{err}");
        },
    );
    assert!(children(&dir).is_empty());
    assert!(!f.agents.exists() && !f.skill.exists());
}

#[test]
fn workflow_policy_change_during_publication_rolls_back_the_entire_install() {
    let (f, pkg, dir, host) = workflow();
    let path = handoff::binding_path(&dir, &f.project).unwrap();
    let policy = host.join("AGENTS.md");
    with_hook(
        move |event| {
            if matches!(event, Event::Replace(file) if file == path) {
                write(&policy, POLICY.replace("offline", "changed"));
            }
            Ok(())
        },
        || {
            let args = ["--runtime-dir", s(&dir), "--workflow-host", s(&host)];
            f.invoke(&pkg, &args, 2, false);
        },
    );
    assert!(text(host.join("AGENTS.md")).contains("changed"));
    assert!(children(&dir).is_empty());
    assert!(!f.agents.exists() && !f.skill.exists());
    f.no_locks();
}

#[test]
fn workflow_hint_refuses_injected_lines_and_oversized_blocks() {
    let (f, pkg, dir, host) = workflow();
    let unsafe_bin = f.root.join("bin\u{2028}other line");
    mkdir(&unsafe_bin);
    f.refused(
        &pkg,
        &["--runtime-dir", s(&unsafe_bin), "--workflow-host", s(&host)],
    );
    let template = pkg.join("templates/portable-block.md");
    let original = text(&template);
    for bad in [
        "Workflow engine hint (JSON path): \"other\".".to_owned(),
        "x".repeat(4500),
    ] {
        write(&template, original.replace(END, &format!("{bad}\n{END}")));
        f.refused(
            &pkg,
            &["--runtime-dir", s(&dir), "--workflow-host", s(&host)],
        );
    }
}
