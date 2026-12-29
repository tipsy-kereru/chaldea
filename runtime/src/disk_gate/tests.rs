use super::*;

fn commit(root: &Path) {
    for args in [
        &["add", "."][..],
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.org",
            "-c",
            "commit.gpgSign=false",
            // Detached maintenance would change .git while a test compares it.
            "-c",
            "maintenance.auto=false",
            "commit",
            "-m",
            "fixture",
        ],
    ] {
        let result = git(root, args).unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
}

fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert!(git(root, &["init"]).unwrap().status.success());
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("src/app"), "initial\n").unwrap();
    fs::write(root.join("secret"), "private\n").unwrap();
    commit(root);
    dir
}

#[test]
fn replacement_directory_hashes_children_but_not_the_deleted_file() -> Result<()> {
    let dir = fixture();
    let root = dir.path();
    let path = root.join("secret");
    fs::remove_file(&path)?;
    fs::create_dir(&path)?;
    fs::write(path.join("child"), "one")?;
    let before = snapshot_worktree(root)?;
    assert!(before.changed_paths.contains("secret"));
    assert!(!before.file_stats.contains_key("secret"));
    fs::write(path.join("child"), "two")?;
    let after = snapshot_worktree(root)?;
    assert_ne!(before.rev_id, after.rev_id);
    assert_eq!(
        check_allowed_paths(root, &before, &after, &[], false)?,
        ["secret/child"]
    );
    assert!(snapshot_worktree(&path).is_err());
    Ok(())
}

#[test]
fn tree_follows_the_snapshot_and_never_a_stale_one() -> Result<()> {
    let dir = fixture();
    let root = dir.path();
    let before = snapshot_worktree(root)?;
    let clean = tree_id(root, &before)?;
    // Same size and timestamp as the committed file: only a content read tells them apart.
    let path = root.join("secret");
    let modified = fs::metadata(&path)?.modified()?;
    fs::write(&path, "PRIVATE\n")?;
    File::options()
        .write(true)
        .open(&path)?
        .set_modified(modified)?;
    let index = root.join(".git/index");
    File::options()
        .write(true)
        .open(&index)?
        .set_modified(modified)?;
    let bytes = fs::read(&index)?;
    let edited = snapshot_worktree(root)?;
    assert_ne!(tree_id(root, &edited)?, clean);
    assert!(tree_id(root, &before).is_err());
    assert_eq!(fs::read(&index)?, bytes);
    Ok(())
}

fn files_under(dir: &Path, found: &mut BTreeMap<std::path::PathBuf, Vec<u8>>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            files_under(&path, found)?;
        } else {
            found.insert(path.clone(), fs::read(&path)?);
        }
    }
    Ok(())
}

#[test]
fn split_index_config_leaves_the_real_git_dir_untouched() -> Result<()> {
    // The checkout's own index may be whole or already split when the setting is on.
    for already_split in [false, true] {
        let dir = fixture();
        let root = dir.path();
        assert!(git(root, &["config", "core.splitIndex", "true"])?
            .status
            .success());
        if already_split {
            fs::write(root.join("staged"), "staged\n")?;
            assert!(git(root, &["add", "staged"])?.status.success());
        }
        fs::write(root.join("secret"), "edited\n")?;
        fs::write(root.join("new"), "untracked\n")?;
        let snapshot = snapshot_worktree(root)?;
        let (mut before, mut after) = (BTreeMap::new(), BTreeMap::new());
        files_under(&root.join(".git"), &mut before)?;
        let shared = |path: &std::path::PathBuf| path.to_string_lossy().contains("sharedindex.");
        assert_eq!(before.keys().any(shared), already_split);
        let tree = tree_id(root, &snapshot)?;
        files_under(&root.join(".git"), &mut after)?;
        assert_eq!(
            before.keys().collect::<Vec<_>>(),
            after.keys().collect::<Vec<_>>()
        );
        assert!(before == after, "a file under .git changed");
        commit(root);
        let committed = git(root, &["rev-parse", "HEAD^{tree}"])?;
        assert_eq!(std::str::from_utf8(&committed.stdout)?.trim(), tree);
    }
    Ok(())
}

#[test]
fn tree_is_computed_without_an_index_file() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    assert!(git(root, &["init"])?.status.success());
    let empty = [
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.org",
        "-c",
        "commit.gpgSign=false",
        "commit",
        "--allow-empty",
        "-m",
        "empty",
    ];
    assert!(git(root, &empty)?.status.success());
    // Some Git versions write an empty index here; the case under test has none.
    let index = root.join(".git/index");
    if index.exists() {
        fs::remove_file(&index)?;
    }
    fs::write(root.join("new"), "untracked\n")?;
    let tree = tree_id(root, &snapshot_worktree(root)?)?;
    assert!(!index.exists());
    commit(root);
    let committed = git(root, &["rev-parse", "HEAD^{tree}"])?;
    assert_eq!(std::str::from_utf8(&committed.stdout)?.trim(), tree);
    Ok(())
}

#[test]
fn alternate_paths_are_quoted_only_when_git_would_split_them() {
    for (path, expected) in [
        ("/srv/repo/.git/objects", "/srv/repo/.git/objects"),
        ("/srv/a:b/objects", r#""/srv/a:b/objects""#),
        ("X:/a;b/objects", r#""X:/a;b/objects""#),
        (r#"/srv/a"b/objects"#, r#""/srv/a\"b/objects""#),
        (r"X:\a\objects", r#""X:\\a\\objects""#),
        (r#"/srv/a\"b"#, r#""/srv/a\\\"b""#),
    ] {
        assert_eq!(alternate_path(path), expected);
    }
}

#[test]
fn tree_is_computed_below_a_path_with_list_separators() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir
        .path()
        .join(if cfg!(windows) { "a;b" } else { "a:b;\"c\\d" });
    fs::create_dir(&root)?;
    assert!(git(&root, &["init"])?.status.success());
    let kept = root.join("kept");
    fs::write(&kept, "committed\n")?;
    // Git stores a file as new as the index again, which would hide an unreachable object store.
    File::options()
        .write(true)
        .open(&kept)?
        .set_modified(SystemTime::now() - Duration::from_secs(60))?;
    commit(&root);
    fs::write(root.join("new"), "untracked\n")?;
    let tree = tree_id(&root, &snapshot_worktree(&root)?)?;
    commit(&root);
    let committed = git(&root, &["rev-parse", "HEAD^{tree}"])?;
    assert_eq!(std::str::from_utf8(&committed.stdout)?.trim(), tree);
    Ok(())
}

#[test]
fn index_only_changes_and_touches_are_not_content_progress() -> Result<()> {
    let dir = fixture();
    let root = dir.path();
    fs::write(root.join("secret"), "changed")?;
    let before = snapshot_worktree(root)?;
    fs::write(root.join("secret"), "changed")?;
    assert!(!snapshot_worktree(root)?.content_changed(&before));
    assert!(git(root, &["add", "secret"])?.status.success());
    let staged = snapshot_worktree(root)?;
    assert_ne!(staged.staged_digest, before.staged_digest);
    assert!(!staged.content_changed(&before));
    fs::write(root.join("src/app"), "edited")?;
    assert!(snapshot_worktree(root)?.content_changed(&staged));
    Ok(())
}

#[test]
fn staged_directory_replaced_by_file_audits_both_paths() -> Result<()> {
    let dir = fixture();
    let root = dir.path();
    let before = snapshot_worktree(root)?;
    fs::remove_file(root.join("src/app"))?;
    fs::remove_dir(root.join("src"))?;
    fs::write(root.join("src"), "replacement")?;
    assert!(git(root, &["add", "-A"])?.status.success());
    let after = snapshot_worktree(root)?;
    assert!(after.git_ok);
    assert_eq!(
        check_allowed_paths(root, &before, &after, &[], false)?,
        ["src", "src/app"]
    );
    assert!(check_allowed_paths(root, &before, &after, &["src".into()], false)?.is_empty());
    Ok(())
}

#[test]
fn dirty_gitlinks_cannot_supply_worker_or_reviewer_evidence() -> Result<()> {
    let dir = fixture();
    let root = dir.path();
    let nested = root.join("nested");
    fs::create_dir(&nested)?;
    assert!(git(&nested, &["init"])?.status.success());
    fs::write(nested.join("tracked"), "clean")?;
    commit(&nested);
    commit(root);
    assert!(snapshot_worktree(root)?.git_ok);
    fs::write(nested.join("tracked"), "first")?;
    let first = snapshot_worktree(root)?;
    fs::write(nested.join("tracked"), "second")?;
    let second = snapshot_worktree(root)?;
    assert!(!first.git_ok && !second.git_ok && !second.diff_check_ok);
    assert!(!verify_two_stable_observations(root, Duration::ZERO)?.0);
    assert_eq!(
        check_allowed_paths(root, &first, &second, &["nested".into()], false)?,
        ["<git-status-failed>"]
    );
    Ok(())
}

#[test]
fn legacy_failure_signature_uses_the_last_ten_logical_lines() {
    let mut result = CommandRunResult {
        command: vec!["git".into(), "verify".into()],
        cwd: String::new(),
        exit_code: 1,
        stdout: " A\rB\r\n".into(),
        stderr: String::new(),
        counts: None,
    };
    assert_eq!(signature(&result), "53496fe2743a2f12");
    result.stdout = "1\r2\r3\r4\r5\r6\r7\r8\u{2028}9\u{85}10".into();
    let fixed = signature(&result);
    result.stderr = "variable progress\r".into();
    assert_eq!(signature(&result), fixed);
}

#[test]
fn inherited_index_and_worktree_cannot_redirect_evidence() -> Result<()> {
    let dir = fixture();
    let other = fixture();
    fs::write(dir.path().join("secret"), "only here")?;
    let mut git = Command::new("git");
    git.env("GIT_DIR", other.path().join(".git"))
        .env("GIT_WORK_TREE", other.path())
        .env("GIT_INDEX_FILE", other.path().join(".git/index"));
    let result = isolate_git(&mut git)
        .current_dir(dir.path())
        .args(["diff", "--name-only"])
        .output()?;
    assert!(result.status.success());
    assert_eq!(std::str::from_utf8(&result.stdout)?.trim(), "secret");
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_exit_codes_retain_the_unsigned_dword() {
    use std::os::windows::process::ExitStatusExt;
    assert_eq!(exit_code(ExitStatus::from_raw(0xc000013a)), 3221225786);
}

#[cfg(unix)]
#[test]
fn signal_changes_the_failure_streak_for_the_same_command() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let run = |signal: &str| -> Result<DodResult> {
        fs::write(dir.path().join("check"), format!("kill -{signal} $$\n"))?;
        run_dod_commands(
            dir.path(),
            &[vec!["sh".into(), "check".into()]],
            Duration::from_secs(5),
        )
    };
    let term = run("TERM")?;
    assert_eq!(term.results[0].exit_code, -15);
    assert_ne!(term.failure_sig, run("KILL")?.failure_sig);
    assert_eq!(term.failure_sig, run("TERM")?.failure_sig);
    Ok(())
}

#[test]
fn two_observations_and_mid_wait_mutation() -> Result<()> {
    let dir = fixture();
    let root = dir.path();
    let base = snapshot_worktree(root)?;
    fs::write(root.join("src/app"), "changed\n")?;
    let (stable, a, b) = verify_two_stable_observations(root, Duration::ZERO)?;
    assert!(stable);
    assert_eq!(a.rev_id, b.rev_id);
    assert_ne!(base.rev_id, b.rev_id);
    let (stable, a, b) = observe(root, || fs::write(root.join("src/app"), "other\n").unwrap())?;
    assert!(!stable);
    assert_ne!(a.rev_id, b.rev_id);
    Ok(())
}

#[test]
fn anchored_globs_and_dotfiles() {
    for (rel, pattern) in [
        (".env", "env"),
        (
            ".github/workflows/verify.yml",
            "github/workflows/verify.yml",
        ),
        ("calc.py", "../calc.py"),
        ("vendor/src/evil.py", "src/*.py"),
        ("src/nested/app.py", "src/*.py"),
        ("deep/nested/secret.py", "*.py"),
        ("vendor/src/nested/app.py", "src/**/*.py"),
    ] {
        assert!(!matches_allowed(rel, pattern), "{rel} {pattern}");
    }
    for (rel, pattern) in [
        ("./src/app.py", "src/app.py"),
        (".env", ".env"),
        ("src/app.py", "src/*.py"),
        ("src/nested/app.py", "src/**/*.py"),
        ("src/app.py", "src/**/*.py"),
    ] {
        assert!(matches_allowed(rel, pattern), "{rel} {pattern}");
    }
}

#[test]
fn dirty_edits_and_unapproved_commits_are_scoped() -> Result<()> {
    let dir = fixture();
    let root = dir.path();
    let violations = |base: &WorktreeSnapshot| {
        check_allowed_paths(
            root,
            base,
            &snapshot_worktree(root)?,
            &["src/".into()],
            false,
        )
    };
    let base = snapshot_worktree(root)?;
    fs::write(root.join("secret"), "committed\n")?;
    commit(root);
    let paths = violations(&base)?;
    assert!(paths.contains(&"secret".into()));
    assert!(paths.iter().any(|p| p.starts_with("<unauthorized-commit:")));
    fs::write(root.join("secret"), "dirty\n")?;
    let dirty = snapshot_worktree(root)?;
    fs::write(root.join("secret"), "other\n")?;
    assert_eq!(violations(&dirty)?, ["secret"]);
    let dirty = snapshot_worktree(root)?;
    fs::write(root.join("src/app"), "allowed\n")?;
    assert!(violations(&dirty)?.is_empty());
    fs::write(root.join("secret"), "committed\n")?;
    assert_eq!(violations(&dirty)?, ["secret"]);
    Ok(())
}

#[test]
fn bad_git_and_staged_whitespace_fail_closed() -> Result<()> {
    let outside = tempfile::tempdir()?;
    let bad = snapshot_worktree(outside.path())?;
    assert!(!bad.git_ok && !bad.diff_check_ok);
    assert_eq!(
        check_allowed_paths(outside.path(), &bad, &bad, &["src/".into()], false)?,
        ["<git-status-failed>"]
    );
    let dir = fixture();
    fs::write(dir.path().join("src/app"), "space  \n")?;
    assert!(git(dir.path(), &["add", "src/app"])?.status.success());
    assert!(!snapshot_worktree(dir.path())?.diff_check_ok);
    Ok(())
}

#[cfg(unix)]
#[test]
fn redirected_files_must_stay_in_scope() -> Result<()> {
    let dir = fixture();
    let root = dir.path();
    let before = snapshot_worktree(root)?;
    std::os::unix::fs::symlink("../secret", root.join("src/link"))?;
    let after = snapshot_worktree(root)?;
    assert_eq!(
        check_allowed_paths(root, &before, &after, &["src/".into()], false)?,
        ["src/link->secret"]
    );
    Ok(())
}

#[test]
fn deterministic_failed_command_signatures() -> Result<()> {
    let dir = fixture();
    let run = |cmd: &str| {
        run_dod_commands(
            dir.path(),
            &[vec!["git".into(), cmd.into()]],
            Duration::from_secs(10),
        )
    };
    let success = run("--version")?;
    assert!(success.passed && success.failure_sig.is_none());
    let failure = run("--bad-argument")?;
    assert!(!failure.passed);
    assert_eq!(failure.failure_sig, run("--bad-argument")?.failure_sig);
    assert_ne!(
        failure.failure_sig,
        run("--another-bad-argument")?.failure_sig
    );
    assert_eq!(
        run_dod_commands(dir.path(), &[vec![]], Duration::ZERO)?
            .failure_sig
            .as_deref(),
        Some("empty-command")
    );
    Ok(())
}
