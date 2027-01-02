use std::fs;
use std::path::Path;
use std::process::Command;

fn package() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn command(cwd: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_chaldea-install"));
    cmd.current_dir(cwd)
        .env("CHALDEA_PACKAGE_ROOT", package())
        .env("HOME", cwd)
        .env("USERPROFILE", cwd);
    cmd
}

fn run(cmd: &mut Command, code: i32) -> String {
    let result = cmd.output().unwrap();
    assert_eq!(result.status.code(), Some(code), "{result:?}");
    String::from_utf8(result.stdout).unwrap()
}

fn project() -> (tempfile::TempDir, std::path::PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    let path = temp.path().canonicalize().unwrap();
    #[cfg(not(unix))]
    let path = temp.path().to_owned();
    (temp, path)
}

#[test]
fn version_help_and_package_root_fallback() {
    let (_temp, cwd) = project();
    let version = fs::read_to_string(package().join("VERSION")).unwrap();
    assert_eq!(
        run(
            command(package())
                .env_remove("CHALDEA_PACKAGE_ROOT")
                .arg("--version"),
            0
        ),
        format!("Chaldea {}\n", version.trim())
    );
    let help = run(command(&cwd).arg("--help"), 0);
    for option in [
        "--target",
        "--project",
        "--skills-dir",
        "--runtime-dir",
        "--check",
        "--project-state-only",
        "atomic no-replace",
    ] {
        assert!(help.contains(option), "{help}");
    }
    for args in [
        &["--unknown"][..],
        &["--target", "invalid"],
        &["--project", "missing"],
        &["--project"],
    ] {
        run(command(&cwd).args(args), 2);
    }
    assert_eq!(fs::read_dir(&cwd).unwrap().count(), 0);
    for version in [None, Some("0.01.2"), Some("v1.0.0"), Some("0.0.0-rc.1")] {
        if let Some(value) = version {
            fs::write(cwd.join("VERSION"), value).unwrap();
        }
        run(
            command(&cwd)
                .env_remove("CHALDEA_PACKAGE_ROOT")
                .arg("--version"),
            2,
        );
    }
}

#[test]
fn missing_elan_prints_lean_notice_without_installing() {
    let (_temp, cwd) = project();
    let stub = cwd.join("stub-bin");
    fs::create_dir(&stub).unwrap();
    let install = || {
        let mut cmd = command(&cwd);
        cmd.env("PATH", &stub)
            .args(["--skills-dir", "chosen skills"]);
        cmd
    };
    let version = fs::read_to_string(package().join("VERSION")).unwrap();
    let notice = format!("NOTICE: Lean toolchain manager elan not found on PATH; agents install it per https://github.com/tipsy-kereru/chaldea/blob/v{}/docs/install.md#6-lean-toolchain", version.trim());
    assert!(run(install().arg("--check"), 1).contains("MISSING_OR_DRIFT:"));
    assert!(!cwd.join("chosen skills").exists());
    for args in [&[][..], &["--check"]] {
        assert_eq!(
            run(install().args(args), 0).lines().last(),
            Some(notice.as_str())
        );
    }
    assert_eq!(fs::read_dir(&stub).unwrap().count(), 0);
    assert!(!run(install().arg("--project-state-only"), 0).contains("NOTICE"));
    let elan = stub.join(format!("elan{}", std::env::consts::EXE_SUFFIX));
    fs::write(&elan, b"#!/bin/sh\nexit 0\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&elan, fs::Permissions::from_mode(0o755)).unwrap();
    }
    assert!(!run(install().arg("--check"), 0).contains("NOTICE"));
}

#[test]
fn installation_and_repair_preserve_broken_settings_and_backups() {
    let (_temp, cwd) = project();
    let active = cwd.join(".chaldea-settings.json");
    let backup = cwd.join(".chaldea-settings.json.bak-existing");
    let good = br#"{"version":1,"mode":"off"}"#;
    fs::write(&active, b"{broken").unwrap();
    fs::write(&backup, good).unwrap();
    let install = || {
        let mut cmd = command(&cwd);
        cmd.args(["--skills-dir", "private skills"]);
        cmd
    };
    run(&mut install(), 0);
    let skill = cwd.join("private skills/chal-run/SKILL.md");
    fs::remove_file(&skill).unwrap();
    run(install().arg("--check"), 1);
    run(&mut install(), 0);
    run(install().arg("--check"), 0);
    assert!(skill.is_file());
    assert_eq!(fs::read(active).unwrap(), b"{broken");
    assert_eq!(fs::read(backup).unwrap(), good);
}

#[test]
fn cwd_home_target_and_literal_shell_metacharacters() {
    let (_temp, cwd) = project();
    let project = cwd.join("project $(touch EXPLOIT) `touch EXPLOIT2`");
    fs::create_dir(&project).unwrap();
    for target in ["agents", "claude"] {
        let mut cmd = command(&cwd);
        cmd.arg("--project")
            .arg(&project)
            .args(["--target", target]);
        assert!(run(&mut cmd, 0).contains("PASS: installed 26 skills."));
        let skills = cwd.join(format!(".{target}/skills"));
        assert!(skills.join("chal-run/SKILL.md").is_file());
        assert!(skills.join("chal-persistent/SKILL.md").is_file());
        assert!(run(cmd.arg("--check"), 0)
            .contains("PASS: 26 skills, license notices, and AGENTS match"));
    }
    run(
        command(&cwd).arg("--project").arg(&project).args([
            "--skills-dir",
            "~/.claude/skills",
            "--check",
        ]),
        0,
    );
    run(
        command(&cwd).arg("--project").arg(&project).args([
            "--target",
            "claude",
            "--skills-dir",
            "",
            "--check",
        ]),
        0,
    );
    assert!(project.join("AGENTS.md").is_file());
    assert!(!cwd.join("EXPLOIT").exists());
    assert!(!cwd.join("EXPLOIT2").exists());
    run(
        command(&cwd).args(["--project-state-only", "--skills-dir", "ignored"]),
        0,
    );
    assert!(!cwd.join("ignored").exists());
    assert!(!cwd.join("AGENTS.md").exists());
}
