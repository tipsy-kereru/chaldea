use super::*;
use lints::{
    formal_sync, installer_block, managed_block_bytes, meta_lints, MODEL, TEMPLATE, WORKFLOW,
};
use tempfile::{tempdir, TempDir};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
}

fn copy(package: &Path, relative: &str) {
    let path = package.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::copy(root().join(relative), path).unwrap();
}

fn package() -> (TempDir, Vec<String>) {
    let dir = tempdir().unwrap();
    for path in [
        "AGENTS.md",
        "VERSION",
        "LICENSE",
        TEMPLATE,
        "skills/catalog.json",
        "skills/respond/LICENSE",
        ".claude-plugin/plugin.json",
        ".cursor-plugin/plugin.json",
    ] {
        copy(dir.path(), path);
    }
    let names = skills::catalog(dir.path()).unwrap();
    for name in &names {
        copy(dir.path(), &format!("skills/{name}/SKILL.md"));
    }
    (dir, names)
}

#[test]
fn archive_inventory_uses_only_the_catalog() {
    let (dir, names) = package();
    copy(dir.path(), "install.sh");
    fs::create_dir(dir.path().join("skills/unpublished")).unwrap();
    fs::write(dir.path().join("skills/unpublished/SKILL.md"), "private").unwrap();
    let files = package_files(dir.path()).unwrap();
    assert_eq!(files.len(), names.len() + 6);
    assert!(files.iter().any(|path| path == "LICENSE"));
    assert!(files.iter().any(|path| path == "skills/respond/LICENSE"));
    assert!(!files.iter().any(|path| path.contains("unpublished")));
    assert!(names
        .iter()
        .all(|name| files.contains(&format!("skills/{name}/SKILL.md"))));
    let run = dir.path().join("skills").join("run");
    let moved = dir.path().join("redirect");
    fs::rename(&run, &moved).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&moved, &run).unwrap();
    #[cfg(windows)]
    assert!(Command::new("cmd")
        .args(["/d", "/c", "mklink", "/J"])
        .arg(&run)
        .arg(&moved)
        .status()
        .unwrap()
        .success());
    assert!(package_files(dir.path())
        .unwrap_err()
        .contains("Redirected"));
}

fn mutate(dir: &Path, relative: &str, old: &str, new: &str) {
    let path = dir.join(relative);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains(old), "missing {old} in {relative}");
    let changed = text.replacen(old, new, 1);
    assert!(!changed.contains("\r\n"));
    fs::write(path, changed).unwrap();
}

fn description_line(text: &str) -> &str {
    text.lines()
        .find(|s| s.starts_with("description: "))
        .unwrap()
}

#[test]
fn current_package_and_copy_meet_every_budget_and_portable_link_contract() {
    let (dir, names) = package();
    for path in [root(), dir.path()] {
        assert_eq!(meta_lints(path, &names), Vec::<String>::new());
        skills::check(path, &names).unwrap();
    }
}

#[test]
fn oversized_root_and_rendered_installer_blocks_fail() {
    let (dir, names) = package();
    let end = "<!-- chaldea:end -->";
    mutate(
        dir.path(),
        "AGENTS.md",
        end,
        &format!("{}\n{end}", "x".repeat(4500)),
    );
    let errors = meta_lints(dir.path(), &names);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("AGENTS.md: managed block is"));
    copy(dir.path(), "AGENTS.md");
    let heading = "### Non-negotiables\n";
    mutate(
        dir.path(),
        TEMPLATE,
        heading,
        &format!("{heading}{}", "Padding prose line.\n".repeat(250)),
    );
    let errors = meta_lints(dir.path(), &names);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("install.sh snippet: managed block is"));
}

#[test]
fn installer_template_substitutes_version_and_json_escaped_root() {
    let rendered = installer_block(root(), "1.2.3", "C:\\맞춤\"root").unwrap();
    assert!(rendered.contains("Chaldea version: 1.2.3\n"));
    assert!(rendered.contains("/v1.2.3/docs/install.md"));
    assert!(rendered.contains(r#"Actual portable skill root (JSON path): "C:\\맞춤\"root"."#));
    let dir = tempdir().unwrap();
    copy(dir.path(), TEMPLATE);
    let file = dir.path().join(TEMPLATE);
    let text = fs::read_to_string(&file).unwrap();
    for invalid in [
        text.replace('\n', "\r\n"),
        text.replace("{skill_root}", "fixed"),
        text.replace("{version}", "fixed"),
    ] {
        fs::write(&file, invalid).unwrap();
        assert!(installer_block(dir.path(), "1.2.3", "root")
            .unwrap_err()
            .contains(TEMPLATE));
    }
}

#[test]
fn managed_block_counts_utf8_bytes_and_checks_single_ordered_markers() {
    let start = "<!-- chaldea:start -->";
    let end = "<!-- chaldea:end -->";
    let pad = 4500 - start.len() - end.len();
    let body = "한".repeat(pad / 3) + &"x".repeat(pad % 3);
    let exact = format!("before{start}{body}{end}after");
    assert_eq!(managed_block_bytes(&exact, "fixture").unwrap(), 4500);
    assert!(
        managed_block_bytes(&format!("{start}{body}x{end}"), "fixture")
            .unwrap_err()
            .contains("4501 UTF-8 bytes")
    );
    for text in [
        "no block".to_owned(),
        format!("{start}{end}{end}"),
        format!("{start}{start}{end}"),
        format!("{end}{start}"),
    ] {
        assert!(managed_block_bytes(&text, "fixture").is_err());
    }
}

#[test]
fn description_limits_count_decoded_characters_including_omp_verbatim_limit() {
    let (dir, names) = package();
    for (name, limit) in [("investigate", 100), ("plan", 360), ("review", 256)] {
        let relative = format!("skills/{name}/SKILL.md");
        let original = fs::read_to_string(root().join(&relative)).unwrap();
        let line = description_line(&original);
        let actual: String =
            serde_json::from_str(line.trim_start_matches("description: ")).unwrap();
        assert!(actual.chars().count() <= limit);
        for len in [limit, limit + 1] {
            let text = original.replacen(
                line,
                &format!("description: \"한{}\"", "d".repeat(len - 1)),
                1,
            );
            fs::write(dir.path().join(&relative), text).unwrap();
            let errors = meta_lints(dir.path(), &names);
            if len == limit {
                assert!(errors.is_empty(), "{errors:?}");
            } else {
                assert_eq!(
                    errors,
                    [format!(
                        "{name}: description is {len} characters; ceiling is {limit} (D021)"
                    )]
                );
            }
        }
        copy(dir.path(), &relative);
    }
    assert!(meta_lints(dir.path(), &names).is_empty());
}

#[test]
fn oversized_leaf_core_and_aggregate_fail_independently() {
    let (dir, names) = package();
    for (name, limit) in [("verify", 8192), ("init", 28672)] {
        let relative = format!("skills/{name}/SKILL.md");
        let path = dir.path().join(&relative);
        let mut data = fs::read(&path).unwrap();
        data.resize(limit + 1, b'x');
        fs::write(&path, data).unwrap();
        assert!(meta_lints(dir.path(), &names).contains(&format!(
            "{name}: SKILL.md is {} UTF-8 bytes; ceiling is {limit} (D021)",
            limit + 1
        )));
        copy(dir.path(), &relative);
    }
    // Exceed the real aggregate ceiling without breaching any single-file ceiling.
    for name in ["run", "route", "init", "context", "discover", "update"] {
        let path = dir.path().join(format!("skills/{name}/SKILL.md"));
        let mut data = fs::read(&path).unwrap();
        data.resize(28672, b'x');
        fs::write(path, data).unwrap();
    }
    let errors = meta_lints(dir.path(), &names);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].starts_with("All skills total"));
    assert!(errors[0].ends_with("ceiling is 188416 (D021)"));
}

#[test]
fn size_and_description_failures_both_reported_and_body_decoy_rejected() {
    let (dir, _) = package();
    let names = [String::from("risk")]; // Independent of remaining aggregate headroom.
    let path = dir.path().join("skills/risk/SKILL.md");
    let original = fs::read_to_string(&path).unwrap();
    let line = description_line(&original);
    let mut text = original
        .replacen(line, &format!("description: \"{}\"", "d".repeat(257)), 1)
        .into_bytes();
    text.resize(8193, b'x');
    fs::write(&path, text).unwrap();
    assert_eq!(
        meta_lints(dir.path(), &names),
        [
            "risk: SKILL.md is 8193 UTF-8 bytes; ceiling is 8192 (D021)",
            "risk: description is 257 characters; ceiling is 256 (D021)",
        ]
    );
    let decoy = original.replacen(&format!("{line}\n"), "", 1) + "\ndescription: \"body decoy\"\n";
    assert!(!decoy.contains("\r\n"));
    fs::write(path, decoy).unwrap();
    assert_eq!(
        meta_lints(dir.path(), &names),
        ["risk: description line is missing"]
    );
}

fn formal_package() -> TempDir {
    let dir = tempdir().unwrap();
    copy(dir.path(), WORKFLOW);
    copy(dir.path(), MODEL);
    dir
}

#[test]
fn current_diagram_and_copy_match_but_modified_transition_fails() {
    let dir = formal_package();
    assert_eq!(
        formal_sync(root()).unwrap(),
        formal_sync(dir.path()).unwrap()
    );
    mutate(
        dir.path(),
        WORKFLOW,
        "Repair --> Revalidation: repairs saved",
        "Repair --> CompletionDecision: repairs saved",
    );
    assert!(formal_sync(dir.path())
        .unwrap_err()
        .contains("Update the model"));
}

#[test]
fn prose_outside_the_diagram_is_not_covered() {
    let dir = formal_package();
    mutate(
        dir.path(),
        WORKFLOW,
        "Maximum **three rounds including the first verdict**",
        "Maximum **five rounds including the first verdict**",
    );
    assert_eq!(
        formal_sync(dir.path()).unwrap(),
        formal_sync(root()).unwrap()
    );
}

#[test]
fn duplicate_or_missing_recorded_hash_fails() {
    let dir = formal_package();
    let line = format!(
        "workflow-diagram-sha256: {}",
        formal_sync(dir.path()).unwrap()
    );
    let duplicate = format!("{line}\n{line}");
    mutate(dir.path(), MODEL, &line, &duplicate);
    assert!(formal_sync(dir.path())
        .unwrap_err()
        .contains("Update the model"));
    mutate(dir.path(), MODEL, &duplicate, "no recorded hash");
    assert!(formal_sync(dir.path())
        .unwrap_err()
        .contains("records no workflow"));
}

#[test]
fn missing_or_duplicate_diagram_fails() {
    let dir = formal_package();
    mutate(
        dir.path(),
        WORKFLOW,
        "```mermaid\nstateDiagram-v2",
        "```text\nstateDiagram-v2",
    );
    let path = dir.path().join(WORKFLOW);
    let expected = "exactly one mermaid stateDiagram-v2";
    assert!(formal_sync(dir.path()).unwrap_err().contains(expected));
    let duplicate = "```mermaid\nstateDiagram-v2\n    [*] --> A\n```\n".repeat(2);
    fs::write(&path, fs::read_to_string(&path).unwrap() + &duplicate).unwrap();
    assert!(formal_sync(dir.path()).unwrap_err().contains(expected));
}

#[test]
fn link_parser_preserves_order_titles_definitions_and_code_exclusions() {
    let markdown = "````md\n```\n[bad](bad.md)\n```\n````\n~~~js\n[bad][undefined]\n~~~\n\
        `[bad](x)` [inline](<spaced name.md> 'title') ![alt](picture.png) [ref][key] [same][]\n\
        [key]: superseded.md\n[same]: <same.md>\n[key]: actual.md\n";
    assert_eq!(
        links(markdown).unwrap(),
        ["spaced name.md", "picture.png", "actual.md", "same.md"]
    );
    assert_eq!(
        links("[text][missing]").unwrap_err(),
        "Undefined reference link: missing"
    );
    assert_eq!(
        links("[missing][]").unwrap_err(),
        "Undefined reference link: missing"
    );
}

#[test]
fn installed_sibling_paths_licenses_fragments_and_file_errors() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("chal-run")).unwrap();
    fs::create_dir(root.join("chal-respond")).unwrap();
    let source = root.join("chal-run/SKILL.md");
    let sibling = root.join("chal-respond/SKILL.md");
    fs::write(
        &sibling,
        "# <b>안녕</b> World!\n# 안녕 World!\n<a id='manual'></a>\n",
    )
    .unwrap();
    fs::write(root.join("chal-respond/LICENSE"), "Copyright").unwrap();
    let text = "# Run\n[local](#run) [sibling](../chal-respond/SKILL.md?x#%EC%95%88%EB%85%95-world-1)\n\
        [license](../chal-respond/%4CICENSE) [anchor][id] [web](https://example.org) [other](//example.org)\n\
        [id]: <../chal-respond/SKILL.md#manual>\n";
    fs::write(&source, text).unwrap();
    let mut checker = LinkChecker::default();
    assert_eq!(checker.check(root, &source, None).unwrap(), 4);
    for (target, message) in [
        ("../respond/LICENSE", "Broken relative link"),
        ("../chal-respond/SKILL.md#missing", "Broken anchor"),
        ("/root/doc.md", "Absolute filesystem link"),
    ] {
        fs::write(&source, format!("[bad]({target})")).unwrap();
        let error = checker.check(root, &source, None).unwrap_err();
        assert!(
            error.starts_with(message) && error.ends_with(target),
            "{error}"
        );
    }
}

#[test]
fn catalog_rejects_unsafe_duplicate_extra_and_mismapped_entries() {
    let (dir, _) = package();
    let file = dir.path().join("skills/catalog.json");
    let catalog: serde_json::Value = read_json(&file).unwrap();
    for (pointer, replacement, diagnostic) in [
        ("/skills/0", "../run", "unique, safe"),
        ("/skills/0", "route", "unique, safe"),
        ("/legacy/caldea-run", "route", "legacy mappings"),
    ] {
        let mut data = catalog.clone();
        *data.pointer_mut(pointer).unwrap() = replacement.into();
        fs::write(&file, data.to_string()).unwrap();
        assert!(skills::catalog(dir.path())
            .unwrap_err()
            .contains(diagnostic));
    }
    let mut extra = catalog;
    extra["version"] = "1.2.3".into();
    fs::write(file, extra.to_string()).unwrap();
    assert!(skills::catalog(dir.path())
        .unwrap_err()
        .contains("only the unversioned"));
}

#[test]
fn invalid_release_metadata_ownership_and_plugin_drift_fail() {
    let (dir, names) = package();
    let path = dir.path();
    let version = read_text(&path.join("VERSION")).unwrap();
    let version = version.trim();
    fs::write(path.join("VERSION"), "01.2.3\n").unwrap();
    assert!(skills::check(path, &names)
        .unwrap_err()
        .contains("numeric SemVer"));
    copy(path, "VERSION");
    let skill = "skills/run/SKILL.md";
    let marker = "<!-- chaldea:managed-skill:v1 -->";
    mutate(path, skill, marker, &format!("{marker}\n{marker}"));
    assert_eq!(
        skills::check(path, &names).unwrap_err(),
        "run: duplicate managed owner marker"
    );
    copy(path, skill);
    mutate(path, skill, version, "0.0.0");
    assert_eq!(
        skills::check(path, &names).unwrap_err(),
        "run: metadata.version does not match VERSION"
    );
    copy(path, skill);
    for manifest in [".claude-plugin/plugin.json", ".cursor-plugin/plugin.json"] {
        mutate(path, manifest, version, "0.0.0");
        assert!(skills::check(path, &names)
            .unwrap_err()
            .starts_with(manifest));
        copy(path, manifest);
    }
}

#[test]
fn source_skills_cannot_link_to_package_only_files() {
    let (dir, names) = package();
    let path = dir.path().join("skills/run/SKILL.md");
    let text = fs::read_to_string(&path).unwrap() + "\n[not portable](../../AGENTS.md)\n";
    fs::write(path, text).unwrap();
    assert_eq!(
        skills::check(dir.path(), &names).unwrap_err(),
        "run: relative link unavailable in portable installation: ../../AGENTS.md"
    );
}

#[test]
fn document_exclusions_do_not_suppress_authored_or_seed_integrity_checks() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    for folder in [
        ".git",
        ".agents",
        ".chaldea-local",
        "target",
        "crates/a/target",
        "temp",
        "references",
        "docs",
    ] {
        fs::create_dir_all(root.join(folder)).unwrap();
        fs::write(root.join(folder).join("test.md"), "[missing](not-here)\n").unwrap();
    }
    let mut errors = Vec::new();
    check_docs(root, &mut LinkChecker::default(), &mut errors);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("docs") && errors[0].contains("not-here"));
    let seed = Source {
        path: "references/test.md".into(),
        sha256: sha256(b"[missing](not-here)\r\n"),
        original_path: None,
    };
    check_hashes(root, &[seed], "Seeded source changed", &mut errors);
    assert_eq!(errors[1], "Seeded source changed: references/test.md");
}

#[test]
fn seeded_links_use_original_parent_and_verify_raw_local_bytes() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let original = root.join("upstream/doc.md");
    let local = root.join("upstream/sibling.md");
    fs::create_dir(root.join("upstream")).unwrap();
    fs::write(&original, "original").unwrap();
    fs::write(&local, "# Sibling\r\n").unwrap();
    fs::write(root.join("seed.md"), "[sibling](sibling.md#sibling)\n").unwrap();
    let manifest = Manifest {
        seeded: vec![Source {
            path: "seed.md".into(),
            sha256: sha256(b"[sibling](sibling.md#sibling)\n"),
            original_path: Some(original.display().to_string()),
        }],
        local_sources: Some(vec![Source {
            path: local.display().to_string(),
            sha256: sha256(b"# Sibling\r\n"),
            original_path: None,
        }]),
    };
    let mut errors = Vec::new();
    let mut checker = LinkChecker::default();
    check_hashes(root, &manifest.seeded, "Seeded source changed", &mut errors);
    assert_eq!(
        check_originals(root, &manifest, &mut checker, &mut errors),
        1
    );
    assert!(errors.is_empty(), "{errors:?}");
    fs::remove_file(original).unwrap();
    fs::write(local, "# Sibling\n").unwrap();
    assert_eq!(
        check_originals(root, &manifest, &mut checker, &mut errors),
        0
    );
    assert_eq!(errors.len(), 2);
    assert!(errors[0].starts_with("Original source path unavailable:"));
    assert!(errors[1].starts_with("Local source missing or changed:"));
}
