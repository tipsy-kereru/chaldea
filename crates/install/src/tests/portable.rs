use super::*;
use percent_encoding::percent_decode_str;
use regex::Regex;
use std::collections::{BTreeSet, HashMap};

fn inventory(root: &Path) -> BTreeSet<String> {
    children(root)
        .iter()
        .filter(|dir| dir.join("SKILL.md").is_file())
        .map(|dir| dir.file_name().unwrap().to_str().unwrap().to_owned())
        .collect()
}

fn assert_links(file: &Path) {
    static INLINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"!?\[[^\]\n]*\]\((<[^>]+>|[^\s)]+)(?:\s+["'][^\n]*?["'])?\)"#).unwrap()
    });
    static DEFINITIONS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^\s*\[([^\]]+)\]:\s*(\S+)").unwrap());
    static REFS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\[([^\]\n]+)\]\[([^\]\n]*)\]").unwrap());
    static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"`[^`\n]+`").unwrap());
    let source = text(file);
    let mut prose = String::new();
    let mut fence = None;
    for line in source.lines() {
        if let Some(marker) = fence {
            if line.starts_with(marker) {
                fence = None;
            }
        } else if line.starts_with("```") || line.starts_with("~~~") {
            let marker = line.as_bytes()[0];
            fence = Some(&line[..line.bytes().take_while(|c| *c == marker).count()]);
        } else {
            prose.push_str(line);
            prose.push('\n');
        }
    }
    let prose = CODE.replace_all(&prose, "");
    let definitions: HashMap<_, _> = DEFINITIONS
        .captures_iter(&prose)
        .map(|m| (m[1].to_owned(), m[2].to_owned()))
        .collect();
    for m in REFS.captures_iter(&prose) {
        let label = if m[2].is_empty() { &m[1] } else { &m[2] };
        assert!(
            definitions.contains_key(label),
            "undefined reference {label}"
        );
    }
    for target in INLINE
        .captures_iter(&prose)
        .map(|m| m[1].to_owned())
        .chain(definitions.into_values())
    {
        let path = target
            .trim_matches(['<', '>'])
            .split(['#', '?'])
            .next()
            .unwrap();
        if path.is_empty()
            || path.starts_with("//")
            || path.split('/').next().unwrap().contains(':')
        {
            continue;
        }
        let path = percent_decode_str(path).decode_utf8().unwrap();
        assert!(
            file.parent().unwrap().join(path.as_ref()).is_file(),
            "{}: {target}",
            file.display()
        );
    }
}

#[test]
fn fresh_install_inventory_portable_links_and_readonly_check() {
    let f = Fixture::new();
    f.check(1);
    assert!(!f.skills.exists() && !f.agents.exists());
    f.install();
    assert_eq!(
        inventory(&f.skills),
        names().map(|name| format!("chal-{name}")).collect()
    );
    for name in names() {
        let path = f.skills.join(format!("chal-{name}/SKILL.md"));
        assert!(text(&path).contains(&format!("\nname: chal-{name}\n")));
        assert_links(&path);
    }
    assert_eq!(
        read(&f.license),
        read(package().join("skills/respond/LICENSE"))
    );
    assert_eq!(
        read(f.skills.join("chal-run/LICENSE")),
        read(package().join("LICENSE"))
    );
    let before = f.snapshot();
    f.check(0);
    assert_eq!(before, f.snapshot());
}

#[test]
fn existing_utf8_without_newline_preserved_and_backed_up() {
    let f = Fixture::new();
    let original = "# 기존 규칙\n질문은 Spokenly로. $() `literal`";
    write(&f.agents, original);
    let original_mode = restrict(&f.agents);
    f.install();
    assert!(text(&f.agents).starts_with(&format!("{original}\n\n")));
    assert_eq!(backups(&f.agents), [original.as_bytes()]);
    assert_eq!(mode(&f.agents), original_mode);
}

#[test]
fn repeated_install_does_not_touch_mtime_or_create_backup() {
    let f = Fixture::new();
    write(&f.agents, "사용자 규칙\n");
    f.install();
    let before = f.snapshot();
    assert!(f.run(&[], 0).0.starts_with("UNCHANGED:"));
    f.check(0);
    assert_eq!(before, f.snapshot());
    assert_eq!(text(&f.agents).matches(START).count(), 1);
}

#[test]
fn replace_block_preserves_prefix_suffix_and_other_markers() {
    let f = Fixture::new();
    let prefix = "# user\r\n<!-- ai-memory:start -->\r\nkeep\r\n<!-- ai-memory:end -->\r\n";
    let suffix = "\r\n## 뒤쪽 규칙\r\n보존";
    write(
        &f.agents,
        format!("{prefix}{START}\r\nold\r\n{END}\r\n{suffix}"),
    );
    f.install();
    assert!(text(&f.agents).starts_with(prefix));
    assert!(text(&f.agents).ends_with(suffix));
    f.check(0);
}

fn assert_version(path: &Path, version: &str) {
    let result = text(path);
    let block = result
        .split_once(START)
        .unwrap()
        .1
        .split_once(END)
        .unwrap()
        .0;
    assert_eq!(
        block
            .lines()
            .filter(|line| line.starts_with("Chaldea version:"))
            .collect::<Vec<_>>(),
        [format!("Chaldea version: {version}")]
    );
}

#[test]
fn unversioned_and_old_agents_gain_current_declared_version() {
    let f = Fixture::new();
    for declaration in [
        "",
        "패키지 버전: 0.3.0\n",
        "패키지 버전: 0.3.0. Caldea 설치 갱신 요청이면 caldea-update를 읽는다.\n",
        "패키지 소스 버전: 0.4.0\n",
        "Caldea 버전: 0.4.0\n",
        "Caldea version: 0.4.0\n",
    ] {
        let original =
            format!("user prefix\r\n{OLD_START}\n{declaration}{OLD_END}\n\r\nuser suffix");
        write(&f.agents, &original);
        let before = f.snapshot();
        f.check(1);
        assert_eq!(before, f.snapshot());
        f.install();
        f.check(0);
        assert_version(&f.agents, &VERSION);
        let result = text(&f.agents);
        assert!(result.starts_with("user prefix\r\n") && result.ends_with("\r\nuser suffix"));
        assert!(backups(&f.agents).contains(&original.into_bytes()));
    }
}

fn change_version(path: &Path, version: &str) {
    write(
        path,
        text(path).replacen(
            &format!("metadata: {{\"version\": \"{}\"}}", *VERSION),
            &format!("metadata: {{\"version\": \"{version}\"}}"),
            1,
        ),
    );
}

#[test]
fn upgrade_declares_selected_package_not_previous_version() {
    let f = Fixture::new();
    f.install();
    let previous = read(&f.agents);
    let next = f.package_copy("next-version");
    write(next.join("VERSION"), format!("{FUTURE}\n"));
    for name in names() {
        change_version(&next.join(format!("skills/{name}/SKILL.md")), FUTURE);
    }
    f.invoke(&next, &["--check"], 1, false);
    assert_eq!(read(&f.agents), previous);
    f.invoke(&next, &[], 0, false);
    f.invoke(&next, &["--check"], 0, false);
    assert_version(&f.agents, FUTURE);
    assert!(backups(&f.agents).contains(&previous));
    let before = f.snapshot();
    f.invoke(&next, &[], 0, false);
    assert_eq!(before, f.snapshot());
}

#[test]
fn install_preserves_harness_policy_block() {
    let f = Fixture::new();
    let block = "<!-- chaldea-harness:start -->\n## Chaldea harness policy\n- coordinator: claude · inherit-parent · default\n<!-- chaldea-harness:end -->\n";
    write(&f.agents, format!("user rules\n{block}"));
    f.install();
    f.check(0);
    let result = text(&f.agents);
    assert_eq!(result.matches(block).count(), 1);
    assert!(result.starts_with(&format!("user rules\n{block}")));
    let managed = result
        .split_once(START)
        .unwrap()
        .1
        .split_once(END)
        .unwrap()
        .0;
    assert!(!managed.contains("chaldea-harness:start") && managed.contains("chal:harness"));
    assert!(f.skills.join("chal-harness/SKILL.md").is_file());
}

#[test]
fn post_legacy_name_directories_never_migrated() {
    let f = Fixture::new();
    for name in [
        "caldea-discover",
        "caldea-harness",
        "caldea-optimize",
        "caldea-persistent",
        "caldea-ratchet",
    ] {
        write(
            f.skills.join(name).join("SKILL.md"),
            legacy(name, "0.4.0", OLD_OWNER),
        );
    }
    f.install();
    f.check(0);
    for name in [
        "caldea-discover",
        "caldea-harness",
        "caldea-optimize",
        "caldea-persistent",
        "caldea-ratchet",
    ] {
        let path = f.skills.join(name).join("SKILL.md");
        assert_eq!(read(&path), legacy(name, "0.4.0", OLD_OWNER));
        assert!(backups(&path).is_empty());
        assert!(f
            .skills
            .join(name.replace("caldea-", "chal-"))
            .join("SKILL.md")
            .is_file());
    }
}

#[test]
fn full_04_upgrade_retires_only_owned_legacy_files() {
    let f = Fixture::new();
    let previous = f.seed_legacy();
    write(
        &f.agents,
        format!("user prefix\n{OLD_START}\nCaldea version: 0.4.0\n{OLD_END}\nuser suffix\n"),
    );
    let before = f.snapshot();
    assert!(f.run(&["--check"], 1).0.contains("LEGACY_MANAGED:"));
    assert_eq!(before, f.snapshot());
    f.install();
    for (path, bytes) in previous {
        assert!(!path.exists());
        assert_eq!(backups(&path), [bytes]);
        let dir = path.parent().unwrap();
        assert_eq!(read(dir.join("user-notes.txt")), b"keep sibling");
        assert_eq!(read(dir.join("SKILL.md.bak-existing")), b"keep old backup");
    }
    assert!(
        text(&f.agents).starts_with("user prefix\n") && text(&f.agents).ends_with("user suffix\n")
    );
    let before = f.snapshot();
    f.install();
    f.check(0);
    assert_eq!(before, f.snapshot());
}

#[test]
fn unmanaged_legacy_files_and_license_are_preserved() {
    let f = Fixture::new();
    for name in ["milestone-loop", "i-have-adhd"] {
        write(
            f.skills.join(name).join("SKILL.md"),
            format!("user document\n{OWNER}\n"),
        );
    }
    write(f.skills.join("i-have-adhd/LICENSE"), "user license");
    let before = f.snapshot();
    f.install();
    f.check(0);
    for (path, (bytes, modified, _)) in before {
        assert_eq!(read(&path), bytes);
        assert_eq!(mtime(&path), modified);
        assert!(backups(&path).is_empty());
    }
}

#[test]
fn orphan_legacy_license_is_not_adopted() {
    let f = Fixture::new();
    let license = f.skills.join("i-have-adhd/LICENSE");
    write(&license, "unmanaged license only");
    f.install();
    assert_eq!(read(&license), b"unmanaged license only");
    assert!(backups(&license).is_empty());
}

#[test]
fn drift_check_never_repairs_and_update_backs_up_all_owned_files() {
    let f = Fixture::new();
    f.install();
    let paths = [
        f.skill.clone(),
        f.skills.join("chal-respond/SKILL.md"),
        f.skills.join("chal-update/SKILL.md"),
        f.license.clone(),
    ];
    for path in &paths {
        write(path, [read(path), b"\nlocal change\n".to_vec()].concat());
    }
    let old_mode = restrict(&f.license);
    let before = f.snapshot();
    f.check(1);
    assert_eq!(before, f.snapshot());
    f.install();
    f.check(0);
    for path in paths {
        assert_eq!(backups(&path), [before[&path].0.clone()]);
    }
    assert_eq!(mode(&f.license), old_mode);
}

#[test]
fn missing_license_is_detected_and_restored() {
    let f = Fixture::new();
    f.install();
    unlink(&f.license);
    let before = f.snapshot();
    f.check(1);
    assert_eq!(before, f.snapshot());
    f.install();
    f.check(0);
}

#[test]
fn unmanaged_late_destination_refused_before_legacy_removal() {
    let f = Fixture::new();
    let previous = f.seed_legacy();
    write(
        f.skills.join("chal-update/SKILL.md"),
        format!("user-owned update\n{OWNER}\n"),
    );
    f.preflight_refused();
    assert!(!f.skill.exists() && !f.agents.exists());
    for (path, bytes) in previous {
        assert_eq!(read(path), bytes);
    }
}

#[test]
fn marker_injection_cannot_adopt_destination() {
    let f = Fixture::new();
    for data in [
        read(package().join("skills/run/SKILL.md")),
        format!("---\nname: chal-run\n---\n{OWNER}\n").into_bytes(),
        [
            legacy("chal-run", "0.4.0", OWNER),
            OLD_OWNER.as_bytes().to_vec(),
        ]
        .concat(),
        vec![0xff],
    ] {
        write(&f.skill, data);
        f.preflight_refused();
    }
}

#[test]
fn license_only_target_is_not_adopted() {
    let f = Fixture::new();
    write(&f.license, "user license");
    f.preflight_refused();
    assert!(!f.skill.exists());
}

#[test]
fn missing_notice_is_restored_but_a_different_license_is_never_replaced() {
    let f = Fixture::new();
    f.install();
    let path = f.skills.join("chal-run/LICENSE");
    unlink(&path);
    f.check(1);
    assert!(!path.exists());
    f.install();
    assert_eq!(read(&path), read(package().join("LICENSE")));
    write(&path, "user license");
    f.preflight_refused();
}

#[test]
fn late_symlinks_refused_before_any_mutation() {
    let f = Fixture::new();
    let other = f.root.join("outside").join("other");
    write(&other, "do not replace");
    for path in [
        f.skills.join("chal-update/SKILL.md"),
        f.skills.join("chal-run/LICENSE"),
        f.license.clone(),
        f.skills.join("i-have-adhd/LICENSE"),
    ] {
        symlink(&other, &path);
        f.preflight_refused();
        assert!(!f.agents.exists() && !f.skill.exists());
        unlink(path);
    }
    assert_eq!(read(other), b"do not replace");
}

#[test]
fn symlink_agents_skill_parent_and_lock_are_refused() {
    let f = Fixture::new();
    let other = f.root.join("outside").join("other.md");
    write(&other, "keep");
    symlink(&other, &f.agents);
    f.preflight_refused();
    unlink(&f.agents);
    let actual = f.root.join("actual");
    mkdir(&actual);
    for link in [f.skills.join("chal-run"), f.project.join(LOCKS[0])] {
        symlink(&actual, &link);
        f.preflight_refused();
        remove_dir_link(&link);
    }
    assert!(children(&actual).is_empty());
}

#[test]
fn malformed_markers_fail_before_any_write() {
    let f = Fixture::new();
    for data in [
        START.to_owned(),
        END.to_owned(),
        format!("{END}\n{START}"),
        format!("{START}\nx\n{END}\n{START}\ny\n{END}"),
        format!("inline {START}\nx\n{END}"),
        OLD_START.to_owned(),
        OLD_END.to_owned(),
        format!("{OLD_END}\n{OLD_START}"),
        format!("{OLD_START}\na\n{OLD_END}\n{START}\nb\n{END}"),
        format!("{START}\n{OLD_END}"),
        format!("{OLD_START}\n{END}"),
        format!("{OLD_START}\na\n{OLD_END}\n{OLD_START}\nb\n{OLD_END}"),
    ] {
        write(&f.agents, data);
        f.preflight_refused();
        assert!(!f.skills.exists());
    }
    write(&f.agents, [0xff]);
    f.preflight_refused();
}

#[test]
fn coexisting_targets_select_actual_root_without_changing_other_skills() {
    let f = Fixture::new();
    f.install();
    let before = snapshot(&f.skills);
    let claude = f.root.join(".claude").join("skills");
    let args = ["--target", "claude", "--skills-dir", s(&claude)];
    f.run(&args, 0);
    assert_eq!(
        inventory(&claude),
        names().map(|name| format!("chal-{name}")).collect()
    );
    assert_eq!(before, snapshot(&f.skills));
    assert!(text(&f.agents).contains(&serde_json::to_string(&claude).unwrap()));
    assert_eq!(text(&f.agents).matches(START).count(), 1);
    f.run(&[args.as_slice(), &["--check"]].concat(), 0);
    f.check(1);
}

#[test]
fn missing_project_lock_and_nonfile_parent() {
    let f = Fixture::new();
    f.run(&["--project", s(&f.root.join("missing"))], 2);
    assert!(f.snapshot().is_empty());
    let lock = f.project.join(LOCKS[0]);
    mkdir(&lock);
    f.run(&[], 2);
    assert!(!f.skills.exists());
    fs::remove_dir(lock).unwrap();
    mkdir(&f.agents);
    f.preflight_refused();
    fs::remove_dir(&f.agents).unwrap();
    write(&f.skills, "not a directory");
    f.preflight_refused();
}

#[test]
fn unknown_destination_siblings_are_preserved() {
    let f = Fixture::new();
    f.install();
    let sibling = f.skill.parent().unwrap().join("user-notes.txt");
    write(&sibling, "keep");
    write(&f.skill, format!("{}\ndrift\n", text(&f.skill)));
    f.install();
    assert_eq!(read(sibling), b"keep");
}

#[test]
fn mixed_package_versions_fail_before_writes() {
    let f = Fixture::new();
    for updated in ["run", "respond", "update", "init"] {
        let pkg = f.package_copy(&format!("mixed {updated}"));
        write(pkg.join("VERSION"), "999.0.0\n");
        change_version(&pkg.join(format!("skills/{updated}/SKILL.md")), "999.0.0");
        f.refused(&pkg, &[]);
        assert!(!f.skills.exists());
    }
}

#[test]
fn required_package_files_must_exist_and_not_be_empty() {
    let f = Fixture::new();
    let pkg = f.package_copy("invalid-source");
    for file in [
        "LICENSE",
        "skills/respond/LICENSE",
        "skills/update/SKILL.md",
        "templates/portable-block.md",
    ] {
        let source = pkg.join(file);
        let original = read(&source);
        for data in [None, Some(""), Some(" \n")] {
            if let Some(bytes) = data {
                write(&source, bytes);
            } else {
                unlink(&source);
            }
            f.refused(&pkg, &[]);
            assert!(!f.skills.exists());
        }
        write(source, original);
    }
}

#[test]
fn invalid_catalog_names_duplicates_and_shape_fail_before_writes() {
    let f = Fixture::new();
    let pkg = f.package_copy("invalid-catalog");
    for i in 0..6 {
        let mut catalog = CATALOG.clone();
        match i {
            0 => catalog["version"] = json!("0.4.0"),
            1 => catalog["skills"][21] = catalog["skills"][0].clone(),
            2 => catalog["skills"][21] = json!("../escape"),
            3 => {
                catalog["skills"].as_array_mut().unwrap().pop();
            }
            4 => catalog["legacy"] = json!({"milestone-loop":"../escape"}),
            _ => catalog["legacy"]["caldea-discover"] = json!("discover"),
        }
        write(pkg.join("skills/catalog.json"), catalog.to_string());
        f.refused(&pkg, &[]);
        assert!(!f.skills.exists());
    }
}

#[test]
fn source_symlink_refused_before_writes() {
    let f = Fixture::new();
    let pkg = f.package_copy("symlink-source");
    let source = pkg.join("skills/update/SKILL.md");
    unlink(&source);
    symlink(&package().join("skills/update/SKILL.md"), &source);
    f.refused(&pkg, &[]);
    assert!(!f.skills.exists());
}

#[test]
fn newer_declared_or_installed_versions_never_downgrade() {
    let f = Fixture::new();
    for (first, last, label) in [
        (START, END, "Chaldea version:"),
        (OLD_START, OLD_END, "Caldea version:"),
        (OLD_START, OLD_END, "Caldea 버전:"),
    ] {
        write(&f.agents, format!("{first}\n{label} {FUTURE}\n{last}\n"));
        f.preflight_refused();
        assert!(!f.skills.exists());
    }
    for label in ["패키지 버전:", "패키지 소스 버전:"] {
        write(
            &f.agents,
            format!("{OLD_START}\n{label} {FUTURE}. 설명 문장\n{OLD_END}\n"),
        );
        f.preflight_refused();
        assert!(!f.skills.exists());
    }
    unlink(&f.agents);
    for (name, owner) in [
        ("chal-run", OWNER),
        ("caldea-run", OLD_OWNER),
        ("milestone-loop", OLD_OWNER),
    ] {
        let path = f.skills.join(name).join("SKILL.md");
        write(&path, legacy(name, FUTURE, owner));
        f.preflight_refused();
        assert!(!f.agents.exists());
        unlink(path);
    }
}

#[test]
fn newer_skill_metadata_is_not_overridden_by_unversioned_agents() {
    let f = Fixture::new();
    f.install();
    write(&f.skill, legacy("chal-run", "1.0.0", OWNER));
    write(&f.agents, format!("{START}\nunversioned\n{END}\n"));
    f.preflight_refused();
}

#[test]
fn ambiguous_or_invalid_declared_versions_conflict() {
    let f = Fixture::new();
    for declaration in [
        "Chaldea version: latest",
        "Chaldea version: 0.4.0\nChaldea version: 0.4.0",
        "Chaldea version: 0.4.0\nCaldea version: 0.4.0",
        "Chaldea version: 0.6.0. trailing prose",
        "패키지 버전: 0.3.0.",
        "패키지 버전: 0.3.0.extra",
        "패키지 버전: 0.3.0. 설명\nCaldea 버전: 0.4.0",
    ] {
        write(&f.agents, format!("{START}\n{declaration}\n{END}\n"));
        f.preflight_refused();
    }
}

#[test]
fn unrelated_version_text_outside_managed_block_is_preserved() {
    let f = Fixture::new();
    let original = "Chaldea version: 99.0.0\nuser-owned example, not a declaration\n";
    write(&f.agents, original);
    f.install();
    assert!(text(&f.agents).starts_with(original));
    f.check(0);
}
