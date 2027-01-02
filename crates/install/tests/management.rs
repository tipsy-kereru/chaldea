use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

fn version() -> &'static str {
    include_str!("../../../VERSION").trim()
}

struct Fixture {
    _temp: tempfile::TempDir,
    root: PathBuf,
    home: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        let root = temp.path().canonicalize().unwrap();
        #[cfg(not(unix))]
        let root = temp.path().to_owned();
        fs::create_dir(root.join("unrelated")).unwrap();
        Self {
            _temp: temp,
            home: root.join("private home"),
            root,
        }
    }

    fn project(&self, name: &str) -> PathBuf {
        let path = self.root.join(name);
        fs::create_dir(&path).unwrap();
        path
    }

    fn locator(&self) -> PathBuf {
        self.root.join(if cfg!(windows) {
            "chaldea-home.json"
        } else {
            ".chaldea-home.json"
        })
    }

    fn default_home(&self) -> PathBuf {
        self.root.join(if cfg!(windows) {
            "Chaldea"
        } else {
            ".local/share/chaldea"
        })
    }

    fn portable(&self) -> PathBuf {
        self.home.join("packages").join(version()).join("portable")
    }

    fn command(&self, binary: &Path) -> Command {
        let mut cmd = Command::new(binary);
        cmd.current_dir(self.root.join("unrelated"))
            .env_remove("CHALDEA_PACKAGE_ROOT")
            .env("HOME", &self.root)
            .env("USERPROFILE", &self.root)
            .env("LOCALAPPDATA", &self.root)
            .stdin(Stdio::piped());
        cmd
    }

    fn source(&self) -> Command {
        let mut cmd = self.command(Path::new(env!("CARGO_BIN_EXE_chaldea-install")));
        let package = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        cmd.env("CHALDEA_PACKAGE_ROOT", package);
        cmd
    }

    fn cli(&self, verb: &str) -> Command {
        let mut cmd = self.source();
        cmd.arg(verb).arg("--home").arg(&self.home);
        cmd
    }

    fn doctor(&self, project: &Path, code: i32) -> Value {
        let bytes = run(
            self.cli("doctor")
                .arg("--project")
                .arg(project)
                .arg("--json"),
            code,
        );
        let report: Value = serde_json::from_slice(&bytes).unwrap();
        assert!(matches!(
            report["recommendation"].as_str(),
            Some("local" | "global" | "hold")
        ));
        assert!(report["global_versions"].is_array());
        for key in ["installed_version", "mode"] {
            let value = report.get(key).unwrap();
            assert!(value.is_null() || value.is_string(), "{report}");
        }
        if code == 2 {
            assert_eq!(report["recommendation"], "hold", "{report}");
        }
        report
    }
}

fn run(cmd: &mut Command, code: i32) -> Vec<u8> {
    let result = cmd.output().unwrap();
    assert_eq!(result.status.code(), Some(code), "{cmd:?}: {result:?}");
    result.stdout
}

// Command::output closes the input pipe without sending a confirmation.
fn without_approval(cmd: &mut Command) {
    let result = cmd.output().unwrap();
    assert!(matches!(result.status.code(), Some(0..=2)), "{result:?}");
}

// Include empty directories and file mtimes without copying the debug executable.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, Option<(u64, SystemTime, fs::Permissions)>> {
    let mut entries = BTreeMap::new();
    let mut pending = vec![root.to_owned()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let info = entry.metadata().unwrap();
            if info.is_dir() {
                pending.push(entry.path());
            }
            let file = info
                .is_file()
                .then(|| (info.len(), info.modified().unwrap(), info.permissions()));
            entries.insert(entry.path(), file);
        }
    }
    entries
}

fn skills(root: &Path) -> Vec<PathBuf> {
    let dirs: Vec<_> = fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|p| {
            let name = p.file_name().unwrap().to_string_lossy();
            p.is_dir() && name.starts_with("chal-")
        })
        .collect();
    assert_eq!(dirs.len(), 26);
    for name in ["chal-run", "chal-respond"] {
        assert!(root.join(name).join("LICENSE").is_file());
    }
    dirs
}

fn assert_current(root: &Path) {
    let metadata = format!(r#"metadata: {{"version": "{}"}}"#, version());
    for dir in skills(root) {
        let text = fs::read_to_string(dir.join("SKILL.md")).unwrap();
        assert_eq!(text.lines().nth(3), Some(metadata.as_str()), "{dir:?}");
    }
}

#[test]
fn global_install_and_pinned_init_require_approval_and_are_idempotent() {
    let f = Fixture::new();
    let project = f.project("한글 project");
    let install = || {
        let mut cmd = f.cli("install");
        cmd.arg("--global");
        cmd
    };
    let empty = snapshot(&f.root);
    let missing = f.doctor(&project, 1);
    assert!(missing["mode"].is_null());
    assert!(missing["installed_version"].is_null());
    assert_eq!(missing["global_versions"], json!([]));
    run(install().arg("--check"), 1);
    without_approval(&mut install());
    assert_eq!(snapshot(&f.root), empty);

    run(install().arg("--yes"), 0);
    let shared = f.portable();
    assert_current(&shared);
    let launcher = f
        .home
        .join(format!("bin/chaldea{}", std::env::consts::EXE_SUFFIX));
    let init = || {
        let mut cmd = f.command(&launcher);
        cmd.arg("init")
            .arg("--project")
            .arg(&project)
            .arg("--home")
            .arg(&f.home)
            .args(["--use", "global", "--pin", version()]);
        cmd
    };
    let published = snapshot(&f.root);
    run(install().arg("--check"), 0);
    run(install().arg("--yes"), 0);
    run(init().arg("--check"), 1);
    without_approval(&mut init());
    assert_eq!(snapshot(&f.root), published);

    run(init().arg("--yes"), 0);
    assert!(!project.join(".agents/skills").exists());
    let routing = fs::read_to_string(project.join("AGENTS.md")).unwrap();
    assert!(routing.contains(&serde_json::to_string(&shared).unwrap()));
    let selected = snapshot(&f.root);
    let report = f.doctor(&project, 0);
    assert_eq!(report["mode"], "global");
    assert_eq!(report["installed_version"], version());
    assert_eq!(report["global_versions"], json!([version()]));
    assert_eq!(report["cli_version"], version());
    assert_eq!(report["root_version"], version());
    assert_eq!(report["skill_count"], 26);
    assert_eq!(report["compatibility"], "pinned");
    assert_eq!(report["content_verified"], true);
    for args in [
        ["--harness", "portable"],
        ["--use", "local"],
        ["--to", version()],
    ] {
        let output = run(
            f.cli("doctor")
                .arg("--project")
                .arg(&project)
                .args(args)
                .arg("--json"),
            2,
        );
        let conflict: Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(conflict["recommendation"], "hold");
    }
    run(init().arg("--check"), 0);
    run(init().arg("--yes"), 0);
    assert_eq!(snapshot(&f.root), selected);
}

#[test]
fn verified_installer_discovers_a_custom_home_and_preserves_project_choice() {
    let f = Fixture::new();
    let p = f.project("new project");
    let init = || {
        let mut cmd = f.source();
        cmd.arg("init").arg("--project").arg(&p);
        cmd
    };
    run(f.cli("install").args(["--global", "--yes"]), 0);
    let before = snapshot(&f.root);
    let report: Value = serde_json::from_slice(&run(init().arg("--json"), 1)).unwrap();
    assert_eq!(report["home"], json!(f.home));
    assert_eq!(report["home_discovered"], true);
    assert_eq!(report["recommendation"], "global");
    assert_eq!(report["skills_root"], json!(f.portable()));
    let portable: Value =
        serde_json::from_slice(&run(init().args(["--harness", "portable", "--json"]), 1)).unwrap();
    assert_eq!(portable["recommendation"], "local");
    run(f.source().args(["update", "--global", "--check"]), 0);
    assert_eq!(snapshot(&f.root), before);

    run(init().args(["--pin", version(), "--yes"]), 0);
    assert!(!p.join(".agents/skills").exists());
    let selected = snapshot(&f.root);
    let status: Value = serde_json::from_slice(&run(
        f.source()
            .arg("doctor")
            .arg("--project")
            .arg(&p)
            .arg("--json"),
        0,
    ))
    .unwrap();
    assert_eq!(status["compatibility"], "pinned");
    assert_eq!(status["skills_root"], json!(f.portable()));
    run(init().arg("--check"), 0);
    assert_eq!(snapshot(&f.root), selected);
}

#[test]
fn adoption_needs_approval_and_registration_never_clobbers_another_home() {
    let f = Fixture::new();
    run(
        f.cli("install")
            .args(["--global", "--no-register", "--yes"]),
        0,
    );
    assert!(!f.locator().exists());
    let before = snapshot(&f.root);
    let preview: Value =
        serde_json::from_slice(&run(f.cli("update").args(["--global", "--json"]), 1)).unwrap();
    assert_eq!(preview["register_home"], json!(f.locator()));
    run(f.cli("update").args(["--global", "--check"]), 1);
    without_approval(f.cli("update").arg("--global"));
    assert_eq!(snapshot(&f.root), before);

    run(f.cli("update").args(["--global", "--yes"]), 0);
    let registered = snapshot(&f.root);
    run(
        f.source()
            .args(["install", "--global", "--home"])
            .arg(f.root.join("other"))
            .arg("--yes"),
        2,
    );
    assert_eq!(snapshot(&f.root), registered);
    let p = f.project("held");
    let bin = f.default_home().join("bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(
        chaldea_settings::handoff::binding_path(&bin, &p).unwrap(),
        b"unresolved registration",
    )
    .unwrap();
    let before = snapshot(&f.root);
    run(
        f.source().args(["init", "--project"]).arg(&p).arg("--yes"),
        2,
    );
    assert_eq!(snapshot(&f.root), before);
}

#[test]
fn unsafe_or_stale_registration_never_falls_back_or_overrides_an_explicit_choice() {
    let f = Fixture::new();
    let project = f.project("untouched");
    run(f.cli("install").args(["--global", "--yes"]), 0);
    let launcher = f
        .home
        .join(format!("bin/chaldea{}", std::env::consts::EXE_SUFFIX));
    let path = f.locator();
    let valid = fs::read(&path).unwrap();
    let held = || {
        let before = snapshot(&f.root);
        let report: Value = serde_json::from_slice(&run(
            f.source()
                .args(["doctor", "--project"])
                .arg(&project)
                .arg("--json"),
            2,
        ))
        .unwrap();
        assert_eq!(report["recommendation"], "hold");
        run(
            f.source()
                .args(["init", "--project"])
                .arg(&project)
                .args(["--use", "local", "--yes"]),
            2,
        );
        assert_eq!(snapshot(&f.root), before);
    };
    for value in [
        json!({"chaldea_home_v1":"relative"}),
        json!({"chaldea_home_v1": f.root.join("absent")}),
        json!({"chaldea_home_v1": f.home, "command":"ignored"}),
        json!([f.home]),
    ] {
        fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
        held();
    }
    fs::write(&path, vec![b' '; 65537]).unwrap();
    held();
    f.doctor(&project, 1);
    run(
        f.command(&launcher)
            .args(["doctor", "--project"])
            .arg(&project)
            .arg("--json"),
        1,
    );
    fs::write(&path, valid).unwrap();
    let link = f.root.join("linked");
    fs::hard_link(&path, &link).unwrap();
    held();
    fs::remove_file(link).unwrap();
    fs::write(launcher, "modified").unwrap();
    held();
}

#[test]
fn discovery_rejects_a_registration_with_additional_access() {
    let f = Fixture::new();
    let project = f.project("private");
    run(f.cli("install").args(["--global", "--yes"]), 0);
    let locator = f.locator();
    #[cfg(windows)]
    {
        // Grant only SYSTEM extra access, never another interactive user.
        let result = Command::new("icacls")
            .arg(&locator)
            .args(["/grant", "*S-1-5-18:W"])
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&locator, fs::Permissions::from_mode(0o620)).unwrap();
    }
    let before = snapshot(&f.root);
    let report: Value = serde_json::from_slice(&run(
        f.source()
            .args(["init", "--project"])
            .arg(&project)
            .arg("--json"),
        2,
    ))
    .unwrap();
    assert!(
        report["error"]
            .as_str()
            .unwrap()
            .contains("private user-owned receipt"),
        "{report}"
    );
    run(
        f.source()
            .args(["init", "--project"])
            .arg(&project)
            .arg("--yes"),
        2,
    );
    assert_eq!(snapshot(&f.root), before);
}

#[test]
fn discovered_home_cannot_turn_an_old_private_release_into_a_project() {
    let f = Fixture::new();
    let old = f.default_home();
    run(
        f.source()
            .args(["install", "--global", "--no-register", "--home"])
            .arg(&old)
            .arg("--yes"),
        0,
    );
    run(f.cli("install").args(["--global", "--yes"]), 0);
    let release = old.join("packages").join(version());
    let before = snapshot(&f.root);
    run(
        f.source()
            .args(["init", "--project"])
            .arg(&release)
            .arg("--yes"),
        2,
    );
    assert_eq!(snapshot(&f.root), before);
    run(
        f.source()
            .args(["install", "--global", "--no-register", "--home"])
            .arg(&old)
            .arg("--check"),
        0,
    );
}

#[test]
fn the_default_home_is_not_a_conflicting_alias_of_itself() {
    let f = Fixture::new();
    let project = f.project("alias");
    let default = f.default_home();
    fs::create_dir_all(&default).unwrap();
    let alias = default.with_file_name("CHALDEA");
    let root = if alias.exists() { &alias } else { &default };
    run(
        f.source()
            .args(["install", "--global", "--home"])
            .arg(root)
            .arg("--yes"),
        0,
    );
    run(
        f.source()
            .args(["init", "--project"])
            .arg(&project)
            .arg("--yes"),
        0,
    );
    let before = snapshot(&f.root);
    run(
        f.source()
            .args(["install", "--global", "--home"])
            .arg(&default)
            .arg("--check"),
        0,
    );
    run(
        f.source()
            .args(["init", "--project"])
            .arg(&project)
            .arg("--check"),
        0,
    );
    assert_eq!(snapshot(&f.root), before);
}

#[test]
fn global_publication_cannot_occupy_the_reserved_locator_or_its_descendants() {
    let f = Fixture::new();
    let path = f.locator();
    let alias = path.with_file_name(path.file_name().unwrap().to_ascii_uppercase());
    let before = snapshot(&f.root);
    for root in [&path, &alias, &alias.join("nested")] {
        for flags in [&["--check"][..], &["--yes"], &["--no-register", "--yes"]] {
            run(
                f.source()
                    .args(["install", "--global", "--home"])
                    .arg(root)
                    .args(flags),
                2,
            );
            assert_eq!(snapshot(&f.root), before);
        }
    }
}

#[test]
fn alias_adoption_preserves_the_original_pinned_selection_across_entry_points() {
    let f = Fixture::new();
    check_pinned_adoption(&f, f.default_home(), "CHALDEA");
}

#[test]
fn unicode_alias_adoption_keeps_the_original_pinned_selection() {
    let f = Fixture::new();
    check_pinned_adoption(&f, f.root.join("Café"), "CAFÉ");
}

#[test]
fn sharp_s_alias_adoption_follows_the_volume_case_rules() {
    let f = Fixture::new();
    check_pinned_adoption(&f, f.root.join("Straße"), "STRAẞE");
}

fn check_pinned_adoption(f: &Fixture, home: PathBuf, alternate: &str) {
    let project = f.project("pinned before discovery");
    run(
        f.source()
            .args(["install", "--global", "--no-register", "--home"])
            .arg(&home)
            .arg("--yes"),
        0,
    );
    run(
        f.source()
            .args(["init", "--home"])
            .arg(&home)
            .arg("--project")
            .arg(&project)
            .args(["--use", "global", "--pin", version(), "--yes"]),
        0,
    );
    let pinned = snapshot(&project);
    let registry = fs::read(home.join("projects.json")).unwrap();
    let alias = home.with_file_name(alternate);
    let adopted = if alias.exists() {
        &alias
    } else {
        // A case-sensitive volume must not let a copied registration redirect a pin.
        fs::create_dir(&alias).unwrap();
        fs::write(alias.join("projects.json"), &registry).unwrap();
        let before = snapshot(&f.root);
        let report: Value = serde_json::from_slice(&run(
            f.source()
                .args(["doctor", "--home"])
                .arg(&alias)
                .arg("--project")
                .arg(&project)
                .arg("--json"),
            2,
        ))
        .unwrap();
        assert!(
            report["error"]
                .as_str()
                .unwrap()
                .contains("Registered global root differs"),
            "{report}"
        );
        assert_eq!(snapshot(&f.root), before);
        &home
    };
    run(
        f.source()
            .args(["install", "--global", "--home"])
            .arg(adopted)
            .arg("--yes"),
        0,
    );
    assert_eq!(snapshot(&project), pinned);
    assert_eq!(fs::read(home.join("projects.json")).unwrap(), registry);
    let bin = home.join(format!("bin/chaldea{}", std::env::consts::EXE_SUFFIX));
    let before = snapshot(&f.root);
    for mut cmd in [f.source(), f.command(&bin)] {
        let report: Value = serde_json::from_slice(&run(
            cmd.args(["doctor", "--project"])
                .arg(&project)
                .arg("--json"),
            0,
        ))
        .unwrap();
        assert_eq!(report["compatibility"], "pinned");
        assert_eq!(report["changes"], json!([]));
    }
    run(
        f.source()
            .args(["init", "--project"])
            .arg(&project)
            .arg("--check"),
        0,
    );
    run(
        f.command(&bin)
            .args(["init", "--project"])
            .arg(&project)
            .arg("--check"),
        0,
    );
    assert_eq!(snapshot(&f.root), before);
    assert_eq!(fs::read(home.join("projects.json")).unwrap(), registry);
}

#[test]
fn a_unicode_spelling_match_cannot_redirect_a_pin_to_a_different_directory() {
    let f = Fixture::new();
    check_pinned_adoption(&f, f.root.join("Straße"), "STRASSE");
}

#[cfg(windows)]
#[test]
fn installed_launcher_keeps_a_verbatim_drive_selection() {
    let f = Fixture::new();
    let project = f.project("verbatim");
    fs::create_dir(&f.home).unwrap();
    let verbatim = f.home.canonicalize().unwrap();
    assert!(verbatim.to_string_lossy().starts_with(r"\\?\"));
    run(
        f.source()
            .args(["install", "--global", "--home"])
            .arg(&verbatim)
            .arg("--yes"),
        0,
    );
    run(
        f.source()
            .args(["init", "--project"])
            .arg(&project)
            .args(["--pin", version(), "--yes"]),
        0,
    );
    let before = snapshot(&f.root);
    let bin = f.home.join("bin/chaldea.exe");
    run(
        f.command(&bin)
            .args(["doctor", "--project"])
            .arg(&project)
            .arg("--json"),
        0,
    );
    run(
        f.command(&bin)
            .args(["init", "--project"])
            .arg(&project)
            .arg("--check"),
        0,
    );
    run(
        f.cli("init").arg("--project").arg(&project).arg("--check"),
        0,
    );
    assert_eq!(snapshot(&f.root), before);
}

#[test]
fn a_modified_release_cannot_be_overwritten_or_selected() {
    let f = Fixture::new();
    let project = f.project("project");
    run(f.cli("install").args(["--global", "--yes"]), 0);
    let skill = f.portable().join("chal-run/SKILL.md");
    let edited = fs::read_to_string(&skill).unwrap() + "\nlocal edit\n";
    fs::write(&skill, &edited).unwrap();
    let before = snapshot(&f.root);
    for flag in ["--check", "--yes"] {
        run(f.cli("install").args(["--global", flag]), 2);
        run(
            f.cli("init").arg("--project").arg(&project).args([
                "--use",
                "global",
                "--pin",
                version(),
                flag,
            ]),
            2,
        );
    }
    assert_eq!(fs::read_to_string(skill).unwrap(), edited);
    assert_eq!(snapshot(&f.root), before);
}

#[test]
fn update_adopts_older_local_skills_without_downgrading_or_losing_project_rules() {
    let f = Fixture::new();
    let project = f.project("legacy");
    let local = project.join(".agents/skills");
    let agents = project.join("AGENTS.md");
    run(
        f.source()
            .arg("--project")
            .arg(&project)
            .arg("--skills-dir")
            .arg(&local),
        0,
    );
    let rules = "Keep the existing project gates.\n";
    fs::write(&agents, rules).unwrap();
    let current = format!(r#"metadata: {{"version": "{}"}}"#, version());
    let older = r#"metadata: {"version": "0.1.0"}"#;
    for dir in skills(&local) {
        let path = dir.join("SKILL.md");
        let text = fs::read_to_string(&path).unwrap();
        fs::write(path, text.replacen(&current, older, 1)).unwrap();
    }
    let update = || {
        let mut cmd = f.cli("update");
        cmd.arg("--project").arg(&project);
        cmd
    };
    let before = snapshot(&f.root);
    let report = f.doctor(&project, 1);
    assert_eq!(report["installed_version"], "0.1.0");
    assert_eq!(report["mode"], "local");
    run(update().args(["--to", version(), "--check"]), 1);
    without_approval(&mut update());
    assert_eq!(snapshot(&f.root), before);

    run(update().args(["--to", version(), "--yes"]), 0);
    assert_current(&local);
    let routing = fs::read_to_string(&agents).unwrap();
    assert!(routing.starts_with(rules));
    assert!(routing.contains(&format!("Chaldea version: {}", version())));
    let upgraded = snapshot(&f.root);
    let report = f.doctor(&project, 0);
    assert_eq!(report["mode"], "local");
    assert_eq!(report["installed_version"], version());
    run(update().arg("--check"), 0);
    run(update().arg("--yes"), 0);
    run(update().args(["--to", "0.1.0", "--yes"]), 2);
    assert_eq!(snapshot(&f.root), upgraded);
}

#[test]
fn batch_update_repairs_only_explicitly_selected_projects() {
    let f = Fixture::new();
    let first = f.project("one project");
    let second = f.project("two project");
    let init = |project: &Path| {
        let mut cmd = f.cli("init");
        cmd.arg("--project").arg(project).args(["--use", "local"]);
        cmd
    };
    let empty = snapshot(&f.root);
    run(init(&first).arg("--check"), 1);
    without_approval(&mut init(&first));
    assert_eq!(snapshot(&f.root), empty);
    for project in [&first, &second] {
        run(init(project).arg("--yes"), 0);
        assert_current(&project.join(".agents/skills"));
        assert_eq!(f.doctor(project, 0)["mode"], "local");
        run(init(project).arg("--check"), 0);
    }
    let missing = &Path::new(".agents")
        .join("skills")
        .join("chal-run")
        .join("SKILL.md");
    fs::remove_file(first.join(missing)).unwrap();
    fs::remove_file(second.join(missing)).unwrap();
    let batch = || {
        let mut cmd = f.cli("update");
        cmd.arg("--projects");
        cmd
    };
    let before = snapshot(&f.root);
    let incomplete = f.doctor(&first, 1);
    assert_eq!(incomplete["skill_count"], 25);
    assert_eq!(incomplete["compatibility"], "incomplete");
    assert_eq!(incomplete["missing"], json!([first.join(missing)]));
    assert_eq!(incomplete["content_verified"], false);
    run(
        batch()
            .arg("--select")
            .arg(&first)
            .arg("--select")
            .arg(&second)
            .arg("--check"),
        1,
    );
    for invalid in ["", ".."] {
        run(
            batch()
                .current_dir(&first)
                .args(["--select", invalid, "--yes"]),
            2,
        );
    }
    let listing: Value = serde_json::from_slice(&run(batch().arg("--json"), 0)).unwrap();
    assert_eq!(listing["inventory_only"], true);
    assert_eq!(listing["projects"].as_array().unwrap().len(), 2);
    run(batch().arg("--select").arg(&first).arg("--check"), 1);
    without_approval(batch().arg("--select").arg(&first));
    without_approval(batch().arg("--yes"));
    assert_eq!(snapshot(&f.root), before);

    let unselected = snapshot(&second);
    run(batch().arg("--select").arg(&first).arg("--yes"), 0);
    assert!(first.join(missing).is_file());
    assert_eq!(snapshot(&second), unselected);
    f.doctor(&first, 0);
    f.doctor(&second, 1);
    let repaired = snapshot(&first);
    run(
        batch()
            .arg("--select")
            .arg(&first)
            .arg("--select")
            .arg(&second)
            .arg("--yes"),
        0,
    );
    assert_eq!(snapshot(&first), repaired);
    assert!(second.join(missing).is_file());
    f.doctor(&second, 0);
    run(
        batch()
            .arg("--select")
            .arg(&first)
            .arg("--select")
            .arg(&second)
            .arg("--check"),
        0,
    );
    fs::rename(&second, f.root.join("moved")).unwrap();
    run(batch().arg("--check"), 0);
    run(batch().arg("--select").arg(&second).arg("--check"), 2);
}

#[test]
fn installed_launcher_switches_locations_without_replacing_shadowed_skills() {
    let f = Fixture::new();
    let p = f.project("switch");
    run(f.cli("install").args(["--global", "--yes"]), 0);
    let bin = f
        .home
        .join(format!("bin/chaldea{}", std::env::consts::EXE_SUFFIX));
    let init = |location: &str| {
        let mut cmd = f.command(&bin);
        cmd.env("CHALDEA_PACKAGE_ROOT", &p)
            .arg("init")
            .arg("--project")
            .arg(&p)
            .args(["--use", location]);
        cmd
    };
    run(init("local").arg("--yes"), 0);
    let local = p.join(".agents/skills");
    assert_current(&local);
    let before = snapshot(&local);
    run(init("global").args(["--pin", version(), "--yes"]), 0);
    assert_eq!(snapshot(&local), before);
    let report = f.doctor(&p, 0);
    assert_eq!(report["mode"], "global");
    assert_eq!(report["pinned"], true);
    assert_eq!(report["skills_root"], json!(f.portable()));
    let selected = snapshot(&f.root);
    run(
        f.source()
            .arg("--project")
            .arg(&p)
            .arg("--skills-dir")
            .arg(&local),
        2,
    );
    run(init("global").args(["--to", "999.0.0", "--yes"]), 2);
    run(init("global").args(["--harness", "native", "--yes"]), 2);
    assert_eq!(snapshot(&f.root), selected);
    run(init("local").arg("--yes"), 0);
    assert_eq!(f.doctor(&p, 0)["mode"], "local");
    assert_eq!(snapshot(&local), before);
}

#[test]
fn legacy_preferences_survive_batch_updates_and_require_explicit_override() {
    let f = Fixture::new();
    run(f.cli("install").args(["--global", "--yes"]), 0);
    for (name, choice) in [
        ("skip", vec!["--skip-version", version()]),
        ("later", vec!["--until-init"]),
        ("pin", vec!["--pin", "0.1.0"]),
    ] {
        let p = f.project(name);
        let local = p.join(".agents/skills");
        run(
            f.source()
                .arg("--project")
                .arg(&p)
                .arg("--skills-dir")
                .arg(&local),
            0,
        );
        for path in skills(&local)
            .iter()
            .map(|s| s.join("SKILL.md"))
            .chain([p.join("AGENTS.md")])
        {
            let text = fs::read_to_string(&path)
                .unwrap()
                .replace(version(), "0.1.0");
            fs::write(path, text).unwrap();
        }
        let old = snapshot(&p);
        run(
            f.cli("update")
                .arg("--project")
                .arg(&p)
                .args(choice)
                .arg("--yes"),
            0,
        );
        let status = f.doctor(&p, 1);
        assert_eq!(status["content_verified"], false);
        assert_eq!(status["installed_version"], "0.1.0");
        assert_eq!(status["pinned"], name == "pin");
        assert_eq!(status["deferred"], name != "pin");
        if name == "pin" {
            let discovered: Value = serde_json::from_slice(&run(
                f.source().args(["init", "--project"]).arg(&p).arg("--json"),
                0,
            ))
            .unwrap();
            assert_eq!(discovered["local_version"], "0.1.0");
            assert_eq!(discovered["global_versions"], json!([version()]));
            assert_eq!(discovered["recommendation"], "local");
            assert_eq!(discovered["target_version"], "0.1.0");
            assert_eq!(snapshot(&p), old);
        }
        run(
            f.cli("update")
                .args(["--projects", "--select"])
                .arg(&p)
                .arg("--yes"),
            0,
        );
        assert_eq!(snapshot(&p), old);
        fs::remove_file(local.join("chal-run/SKILL.md")).unwrap();
        assert_eq!(f.doctor(&p, 1)["content_verified"], false);
        if name == "pin" {
            run(
                f.cli("update")
                    .arg("--project")
                    .arg(&p)
                    .args(["--to", version(), "--yes"]),
                2,
            );
        }
        let explicit = if name == "pin" { "--pin" } else { "--to" };
        run(
            f.cli("init")
                .arg("--project")
                .arg(&p)
                .args([explicit, version(), "--yes"]),
            0,
        );
        assert_current(&local);
    }
}

#[test]
fn selected_batch_isolates_a_holding_project_and_preserves_unselected_projects() {
    let f = Fixture::new();
    run(f.cli("install").args(["--global", "--yes"]), 0);
    let [a, b, c] = ["held", "repair", "unselected"].map(|n| f.project(n));
    let missing = ".agents/skills/chal-run/SKILL.md";
    for p in [&a, &b, &c] {
        run(
            f.cli("init")
                .arg("--project")
                .arg(p)
                .args(["--use", "local", "--yes"]),
            0,
        );
        fs::remove_file(p.join(missing)).unwrap();
    }
    fs::create_dir(a.join(".chaldea-install.lock")).unwrap();
    let held = snapshot(&a);
    let other = snapshot(&c);
    run(
        f.cli("update")
            .args(["--projects", "--select"])
            .arg(&a)
            .arg("--select")
            .arg(&b)
            .arg("--yes"),
        2,
    );
    assert_eq!(held, snapshot(&a));
    assert_eq!(other, snapshot(&c));
    assert!(b.join(missing).is_file());
}

#[test]
fn temporarily_unavailable_releases_do_not_erase_a_local_skip() {
    let f = Fixture::new();
    run(f.cli("install").args(["--global", "--yes"]), 0);
    let project = f.project("do not reoffer");
    run(
        f.cli("init")
            .arg("--project")
            .arg(&project)
            .args(["--use", "local", "--yes"]),
        0,
    );
    let future = f.project("future");
    fs::write(future.join("VERSION"), "999.0.0").unwrap();
    let mut update = f.cli("update");
    update
        .arg("--project")
        .arg(&project)
        .arg("--from")
        .arg(&future);
    run(update.args(["--skip-version", "999.0.0", "--yes"]), 0);
    let before = snapshot(&f.root);
    run(
        f.cli("update").arg("--project").arg(&project).arg("--yes"),
        0,
    );
    let report: Value = serde_json::from_slice(&run(
        f.cli("update")
            .arg("--project")
            .arg(&project)
            .arg("--from")
            .arg(&future)
            .arg("--json"),
        0,
    ))
    .unwrap();
    assert_eq!(report["target_version"], version());
    assert_eq!(report["deferred"], true);
    assert_eq!(snapshot(&f.root), before);
}

#[test]
fn default_home_still_checks_registered_root_ownership() {
    let f = Fixture::new();
    let home = f.default_home();
    let parent = f.project("parent");
    let child = parent.join("child");
    fs::create_dir(&child).unwrap();
    run(
        f.source()
            .arg("init")
            .arg("--home")
            .arg(&home)
            .arg("--project")
            .arg(&parent)
            .arg("--skills-dir")
            .arg(child.join(".agents/skills"))
            .args(["--use", "local", "--yes"]),
        0,
    );
    let before = snapshot(&f.root);
    for dir in [child, parent.join("CHILD")] {
        if dir.is_dir() {
            run(
                f.source()
                    .env("LOCALAPPDATA", &f.root)
                    .arg("init")
                    .arg("--project")
                    .arg(dir)
                    .args(["--use", "local", "--yes"]),
                2,
            );
        }
    }
    assert_eq!(snapshot(&f.root), before);
    run(f.cli("install").args(["--global", "--yes"]), 0);
    let registered = snapshot(&f.root);
    run(
        f.source()
            .args(["init", "--project"])
            .arg(parent.join("child"))
            .args(["--use", "local", "--yes"]),
        2,
    );
    assert_eq!(snapshot(&f.root), registered);
}

#[test]
fn declarations_are_not_installation_evidence_or_migration_authority() {
    let f = Fixture::new();
    let p = f.project("native");
    let agents = p.join("AGENTS.md");
    fs::write(&agents,format!("<!-- chaldea:start -->\nChaldea version: {}\nNative plugin only\n<!-- chaldea:end -->\n",version())).unwrap();
    let before = snapshot(&p);
    assert!(f.doctor(&p, 2)["installed_version"].is_null());
    for action in ["init", "update"] {
        run(
            f.cli(action)
                .arg("--project")
                .arg(&p)
                .args(["--use", "local", "--yes"]),
            2,
        );
    }
    assert_eq!(snapshot(&p), before);
    let other = f.project("missing");
    run(
        f.cli("init")
            .arg("--project")
            .arg(&other)
            .args(["--use", "local", "--yes"]),
        0,
    );
    fs::remove_dir_all(other.join(".agents")).unwrap();
    let report = f.doctor(&other, 1);
    assert!(report["installed_version"].is_null());
    assert_eq!(report["declared_version"], version());
}

#[test]
fn a_local_root_has_one_owner_and_nested_markers_do_not_hide_workflow_holds() {
    let f = Fixture::new();
    let parent = f.project("outer");
    let child = parent.join("inner");
    fs::create_dir(&child).unwrap();
    let local = child.join(".agents/skills");
    run(
        f.cli("init")
            .arg("--project")
            .arg(&parent)
            .arg("--skills-dir")
            .arg(&local)
            .args(["--use", "local", "--yes"]),
        0,
    );
    let before = snapshot(&parent);
    run(
        f.cli("init")
            .arg("--project")
            .arg(&child)
            .args(["--use", "local", "--yes"]),
        2,
    );
    assert_eq!(snapshot(&parent), before);
    fs::create_dir(child.join(".git")).unwrap();
    let nested = child.join("nested");
    fs::create_dir(&nested).unwrap();
    let bin = f.home.join("bin");
    fs::create_dir(&bin).unwrap();
    let receipt = chaldea_settings::handoff::binding_path(&bin, &parent).unwrap();
    fs::write(&receipt, b"unresolved registration").unwrap();
    let before = snapshot(&parent);
    let report = f.doctor(&nested, 2);
    assert!(report["error"].as_str().unwrap().contains("registration"));
    run(
        f.cli("init")
            .arg("--project")
            .arg(&nested)
            .args(["--use", "local", "--yes"]),
        2,
    );
    assert_eq!(snapshot(&parent), before);
}

#[test]
fn mixed_metadata_and_ambiguous_portable_roots_require_reconciliation() {
    let f = Fixture::new();
    let project = f.project("ambiguous");
    let agents = project.join(".agents/skills");
    let claude = project.join(".claude/skills");
    for root in [&agents, &claude] {
        run(
            f.source()
                .arg("--project")
                .arg(&project)
                .arg("--skills-dir")
                .arg(root),
            0,
        );
    }
    fs::remove_file(project.join("AGENTS.md")).unwrap();
    let before = snapshot(&f.root);
    let report = f.doctor(&project, 2);
    assert!(report["error"].as_str().unwrap().contains("--target"));
    run(f.cli("init").arg("--project").arg(&project).arg("--yes"), 2);
    run(
        f.cli("doctor")
            .arg("--project")
            .arg(&project)
            .args(["--target", "claude"]),
        1,
    );
    assert_eq!(snapshot(&f.root), before);

    let path = agents.join("chal-ratchet/SKILL.md");
    let text = fs::read_to_string(&path)
        .unwrap()
        .replace(version(), "0.1.0");
    fs::write(path, text).unwrap();
    let before = snapshot(&f.root);
    let report = f.doctor(&project, 2);
    let error = report["error"].as_str().unwrap();
    assert!(error.contains("Mixed skill versions") && error.contains("chal-ratchet"));
    assert_eq!(report["cli_version"], version());
    assert_eq!(report["content_verified"], false);
    assert_eq!(snapshot(&f.root), before);
}

#[test]
fn doctor_does_not_substitute_another_release_for_an_invalid_global_pin() {
    let f = Fixture::new();
    let project = f.project("pinned");
    run(f.cli("install").args(["--global", "--yes"]), 0);
    run(
        f.cli("init").arg("--project").arg(&project).args([
            "--use",
            "global",
            "--pin",
            version(),
            "--yes",
        ]),
        0,
    );
    let catalog = f.portable().parent().unwrap().join("skills/catalog.json");
    let original = fs::read(&catalog).unwrap();
    fs::write(&catalog, include_bytes!("../src/tests/catalog-0.41.0.json")).unwrap();
    let before = snapshot(&f.root);
    let report = f.doctor(&project, 2);
    assert_eq!(report["root_version"], version());
    assert_eq!(report["compatibility"], "hold");
    run(
        f.cli("update").arg("--project").arg(&project).arg("--yes"),
        2,
    );
    assert_eq!(snapshot(&f.root), before);
    fs::write(catalog, original).unwrap();
    fs::remove_file(f.portable().join("chal-ratchet/SKILL.md")).unwrap();
    let before = snapshot(&f.root);
    let report = f.doctor(&project, 2);
    assert!(report["error"].as_str().unwrap().contains("chal-ratchet"));
    assert!(report["error"].as_str().unwrap().contains("Incomplete"));
    assert_eq!(snapshot(&f.root), before);
}

#[test]
fn unsafe_local_inputs_are_not_adopted_even_with_yes() {
    let f = Fixture::new();
    let project = f.project("conflict");
    let path = project.join(".agents/skills/chal-run/SKILL.md");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    for contents in [
        "user-owned skill\n",
        concat!(
            "---\nname: chal-run\ndescription: \"Future\"\n",
            "metadata: {\"version\": \"999.0.0\"}\n---\n",
            "<!-- chaldea:managed-skill:v1 -->\n",
        ),
    ] {
        fs::write(&path, contents).unwrap();
        let before = snapshot(&f.root);
        f.doctor(&project, 2);
        for flag in ["--check", "--yes"] {
            run(
                f.cli("init")
                    .arg("--project")
                    .arg(&project)
                    .args(["--use", "local", flag]),
                2,
            );
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), contents);
        assert_eq!(snapshot(&f.root), before);
    }
}
