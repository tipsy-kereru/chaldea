use crate::fsops::{read_file, same_path};
use crate::{Change, Options};
use anyhow::{bail, ensure, Context, Result};
use chaldea_settings::handoff::{self, valid_version};
use regex::{Captures, Regex};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub const START: &str = "<!-- chaldea:start -->";
pub const END: &str = "<!-- chaldea:end -->";
pub const OLD_START: &str = "<!-- caldea-workflow:start -->";
pub const OLD_END: &str = "<!-- caldea-workflow:end -->";
pub const OWNER: &str = "<!-- chaldea:managed-skill:v1 -->";
pub const OLD_OWNER: &str = "<!-- caldea-workflow:managed-skill:v1 -->";
pub const MARKERS: [&str; 4] = [START, END, OLD_START, OLD_END];
pub const COUNT: usize = 26;
pub(crate) static CATALOG: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../../skills/catalog.json")).unwrap());
static STABLE_041: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("tests/catalog-0.41.0.json")).unwrap());
static STABLE_047: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("tests/catalog-0.47.0.json")).unwrap());

pub(crate) fn compare_versions(left: &str, right: &str) -> std::cmp::Ordering {
    // Validated decimal components have no leading zeros; no integer overflow limit.
    fn key(s: &str) -> (usize, &str) {
        (s.len(), s)
    }
    left.split('.').map(key).cmp(right.split('.').map(key))
}

pub(crate) fn refuse_downgrade(
    installed: &str,
    version: &str,
    location: impl std::fmt::Display,
) -> Result<()> {
    if compare_versions(installed, version).is_gt() {
        bail!("Refusing automatic downgrade from {installed} to {version}: {location}");
    }
    Ok(())
}

pub(crate) fn declaration(text: &str) -> Result<Option<(Range<usize>, Option<&str>)>> {
    let (first, last) = match MARKERS.map(|marker| text.matches(marker).count()) {
        [0, 0, 0, 0] => return Ok(None),
        [1, 1, 0, 0] => (START, END),
        [0, 0, 1, 1] => (OLD_START, OLD_END),
        _ => bail!("Duplicate, mixed, or incomplete Chaldea managed markers."),
    };
    let start = text.find(first).unwrap();
    let end = text.find(last).unwrap();
    let line_end = |i: usize| {
        let tail = &text[i..];
        if tail.starts_with("\r\n") {
            Some(i + 2)
        } else if tail.starts_with(['\n', '\r']) {
            Some(i + 1)
        } else if tail.is_empty() {
            Some(i)
        } else {
            None
        }
    };
    let body = line_end(start + first.len());
    let after = line_end(end + last.len());
    ensure!(
        start < end
            && (start == 0 || text[..start].ends_with(['\r', '\n']))
            && text[..end].ends_with(['\r', '\n'])
            && body.is_some()
            && after.is_some(),
        "Managed markers must occupy separate lines in start/end order."
    );
    let mut declared = None;
    // Historical Korean package declarations could continue with a prose sentence.
    for line in text[body.unwrap()..end].split([
        '\r', '\n', '\x0b', '\x0c', '\x1c', '\x1d', '\x1e', '\u{85}', '\u{2028}', '\u{2029}',
    ]) {
        for label in [
            "Chaldea version:",
            "Caldea version:",
            "Caldea 버전:",
            "패키지 버전:",
            "패키지 소스 버전:",
        ] {
            let Some(value) = line.trim().strip_prefix(label) else {
                continue;
            };
            let mut value = value.trim();
            if label.starts_with("패키지") {
                if let Some((number, _)) = value.split_once(char::is_whitespace) {
                    if let Some(number) = number.strip_suffix('.') {
                        value = number;
                    }
                }
            }
            ensure!(
                declared.is_none() && valid_version(value),
                "Ambiguous or malformed managed version declaration."
            );
            declared = Some(value);
        }
    }
    Ok(Some((start..after.unwrap(), declared)))
}

fn managed_block(text: &str, version: &str) -> Result<Option<Range<usize>>> {
    let Some((range, declared)) = declaration(text)? else {
        return Ok(None);
    };
    if let Some(installed) = declared {
        refuse_downgrade(installed, version, "AGENTS.md managed block")?;
    }
    Ok(Some(range))
}

fn merge_agents(text: &str, version: &str, expected: &str) -> Result<Vec<u8>> {
    if let Some(block) = managed_block(text, version)? {
        Ok([&text[..block.start], expected, &text[block.end..]]
            .concat()
            .into_bytes())
    } else {
        let separator = if text.is_empty() || text.ends_with("\n\n") {
            ""
        } else if text.ends_with('\n') {
            "\n"
        } else {
            "\n\n"
        };
        Ok([text, separator, expected].concat().into_bytes())
    }
}

#[test]
fn version_order_matches_decimal_triples_without_a_machine_word_limit() {
    let values = [0u128, 1, 9, 10, 99, 100, u128::MAX];
    let mut versions = Vec::new();
    for x in values {
        for y in values {
            for z in values {
                versions.push((x, y, z));
            }
        }
    }
    for &a in &versions {
        let left = format!("{}.{}.{}", a.0, a.1, a.2);
        for &b in &versions {
            let right = format!("{}.{}.{}", b.0, b.1, b.2);
            assert_eq!(compare_versions(&left, &right), a.cmp(&b));
        }
    }
    assert!(compare_versions(
        &format!("0.0.{}0", u128::MAX),
        &format!("0.0.{}", u128::MAX)
    )
    .is_gt());
}

pub(crate) fn required(path: &Path) -> Result<Vec<u8>> {
    read_file(path)?
        .filter(|bytes| !bytes.iter().all(u8::is_ascii_whitespace))
        .with_context(|| format!("Missing or empty required package file: {}", path.display()))
}

fn plan_notice(
    package: &Path,
    path: PathBuf,
    files: &mut Vec<Change>,
    owned: impl FnOnce() -> Result<bool>,
) -> Result<()> {
    let notice = required(&package.join("LICENSE"))?;
    let old = read_file(&path)?;
    if let Some(bytes) = &old {
        if bytes == &notice {
            return Ok(());
        }
        // Only the original 0.40.0 notice (LF or CRLF) may migrate to MIT.
        ensure!(
            matches!(
                format!("{:x}", Sha256::digest(bytes)).as_str(),
                "2f0c8e5bc64bd990ceab81cc774437baa0e7865cbe1333aa5985e404c83d76cf"
                    | "09f960c8e8d700a73355b0cd50b5f186b6b2b46dbe42792f476cc894fd2ff51e"
            ) && std::str::from_utf8(&notice)?
                .lines()
                .eq(include_str!("../../../LICENSE").lines())
                && owned()?,
            "Preserving a conflicting license notice: {}",
            path.display()
        );
    }
    files.push(Change {
        path,
        old,
        new: Some(notice),
        install_mode: None,
        retired_parent: None,
    });
    Ok(())
}

// Only immutable reconstruction and managed selection may use historical
// inventories. Source publication and direct installation require the current one.
pub(crate) fn catalog(bytes: &[u8], installed: Option<&str>) -> Result<Value> {
    let data: Value = serde_json::from_slice(bytes)?;
    let (expected_catalog, count) = match installed {
        Some("0.41.0") => (&*STABLE_041, 23),
        Some("0.42.0" | "0.43.0" | "0.44.0" | "0.45.0" | "0.46.0" | "0.47.0") => (&*STABLE_047, 24),
        _ => (&*CATALOG, COUNT),
    };
    ensure!(
        data == *expected_catalog,
        "Incomplete or incompatible skills/catalog.json; use the matching verified package"
    );
    let names = data["skills"].as_array().context("Invalid skill list")?;
    let mut unique = HashSet::new();
    ensure!(
        names.len() == count
            && names.iter().all(|value| value.as_str().is_some_and(|name| {
                name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                    && unique.insert(name)
            })),
        "Catalog must contain the exact release inventory of unique safe names."
    );
    let mut expected = serde_json::json!({"milestone-loop":"run", "i-have-adhd":"respond"});
    for &name in &unique {
        if !matches!(
            name,
            "discover" | "harness" | "optimize" | "persistent" | "ratchet" | "ruminate" | "meditate"
        ) {
            expected[format!("caldea-{name}")] = Value::from(name);
        }
    }
    ensure!(
        data["legacy"] == expected,
        "Invalid catalog legacy mapping."
    );
    ensure!(
        ["run", "route", "init", "respond", "update", "persistent"]
            .iter()
            .all(|name| unique.contains(name)),
        "Catalog is missing required entry skills."
    );
    Ok(data)
}

#[test]
fn only_the_exact_installed_stable_inventory_is_historical() {
    let bytes = include_bytes!("tests/catalog-0.41.0.json");
    assert!(catalog(bytes, None).is_err());
    assert!(catalog(bytes, Some("0.42.0")).is_err());
    for i in 0..4 {
        let mut data = STABLE_041.clone();
        match i {
            0 => {
                data["skills"].as_array_mut().unwrap().pop();
            }
            1 => data["skills"][4] = Value::from("ratchet"),
            2 => data["skills"][4] = Value::from("../outside"),
            _ => data["legacy"]["caldea-ratchet"] = Value::from("ratchet"),
        }
        assert!(catalog(&serde_json::to_vec(&data).unwrap(), Some("0.41.0")).is_err());
    }
}

#[test]
fn ratchet_inventory_is_only_valid_for_its_installed_releases() {
    let bytes = include_bytes!("tests/catalog-0.47.0.json");
    let current = include_bytes!("../../../skills/catalog.json");
    for version in ["0.42.0", "0.43.0", "0.44.0", "0.45.0", "0.46.0", "0.47.0"] {
        assert!(catalog(bytes, Some(version)).is_ok());
        assert!(catalog(current, Some(version)).is_err());
    }
    assert!(catalog(bytes, None).is_err());
    for version in ["0.41.0", "0.42.1", "0.47.1", "0.48.0"] {
        assert!(catalog(bytes, Some(version)).is_err());
    }
}

pub(crate) fn skill_header(
    content: &[u8],
    name: &str,
    source_version: Option<&str>,
) -> Option<String> {
    let text = std::str::from_utf8(content).ok()?;
    let normalized;
    let text = if source_version.is_none() && text.contains("\r\n") {
        normalized = text.replace("\r\n", "\n");
        &normalized
    } else {
        text
    };
    let mut lines = text.split_terminator('\n');
    if lines.next()? != "---" || lines.next()?.strip_prefix("name: ")? != name {
        return None;
    }
    let description = lines.next()?.strip_prefix("description: ")?;
    let metadata = lines.next()?.strip_prefix("metadata: ")?;
    if !description.starts_with('"')
        || !description.ends_with('"')
        || !metadata.starts_with('{')
        || !metadata.ends_with('}')
        || lines.next()? != "---"
    {
        return None;
    }
    let owner = lines.next()?;
    if !matches!(owner, OWNER | OLD_OWNER)
        || !(text.ends_with('\n') || lines.next().is_some())
        || text.matches(OWNER).count() + text.matches(OLD_OWNER).count() != 1
    {
        return None;
    }
    let description: String = serde_json::from_str(description).ok()?;
    let metadata: Value = serde_json::from_str(metadata).ok()?;
    let version = metadata["version"].as_str()?;
    if description.trim().is_empty()
        || metadata.as_object()?.len() != 1
        || !valid_version(version)
        || source_version.is_some_and(|expected| version != expected || owner != OWNER)
    {
        return None;
    }
    Some(version.to_owned())
}

fn portable(content: &[u8], name: &str, names: &HashSet<&str>) -> Vec<u8> {
    static LINKS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?m)(\]\(<?|^\s*\[[^\]\n]+\]:\s*<?)\.\./([a-z][a-z0-9-]*)/").unwrap()
    });
    let text = std::str::from_utf8(content).unwrap().replacen(
        &format!("\nname: {name}\n"),
        &format!("\nname: chal-{name}\n"),
        1,
    );
    LINKS
        .replace_all(&text, |m: &Captures| {
            if names.contains(&m[2]) {
                format!("{}../chal-{}/", &m[1], &m[2])
            } else {
                m[0].to_owned()
            }
        })
        .into_owned()
        .into_bytes()
}

pub const RUNTIME: &str = if cfg!(windows) {
    "chaldea-runtime.exe"
} else {
    "chaldea-runtime"
};
pub const RECEIPT: &str = "chaldea-runtime.sha256";

fn runtime_receipt<'a>(receipt: &'a [u8], bytes: &[u8], path: &Path) -> Result<(&'a str, &'a str)> {
    let (version, digest) = std::str::from_utf8(receipt)?
        .strip_suffix('\n')
        .and_then(|line| line.split_once(' '))
        .with_context(|| format!("Invalid runtime receipt for {}", path.display()))?;
    ensure!(
        valid_version(version) && digest == format!("{:x}", Sha256::digest(bytes)),
        "Invalid receipt or modified runtime: {}",
        path.display()
    );
    Ok((version, digest))
}

pub fn plan_runtime(
    options: &Options,
    root: &Path,
    files: &mut Vec<Change>,
) -> Result<Option<handoff::Binding>> {
    let bin = options.package.join("bin");
    let source = bin.join(RUNTIME);
    let bytes = required(&source)?;
    let receipt = required(&bin.join(RECEIPT))?;
    let (version, digest) = runtime_receipt(&receipt, &bytes, &source)?;
    ensure!(
        version == options.version
            && std::str::from_utf8(&required(&options.package.join("VERSION"))?)?.trim()
                == options.version,
        "Runtime receipt does not match package VERSION: {}",
        source.display()
    );

    let binding = if let Some(host) = &options.workflow_host {
        host.check()?;
        let approved = handoff::prepare(&host.path, digest)?;
        ensure!(
            approved.version == version,
            "Workflow binding requires a matching installer and runtime version"
        );
        Some(approved)
    } else {
        None
    };

    let path = root.join(RUNTIME);
    let marker = root.join(RECEIPT);
    let (old, old_receipt) = if binding.is_some() {
        // Use the supervisor's file checks before offering a workflow install.
        let old = if crate::fsops::inspect(&path)?.is_some() {
            use std::io::Read;
            let mut binary = Vec::new();
            handoff::open_regular(&path)?.read_to_end(&mut binary)?;
            Some(binary)
        } else {
            None
        };
        (old, handoff::read_receipt(&marker)?)
    } else {
        (read_file(&path)?, read_file(&marker)?)
    };
    let binary_changed = old.as_deref() != Some(bytes.as_slice());
    let receipt_changed = old_receipt.as_deref() != Some(receipt.as_slice());
    if binary_changed || receipt_changed {
        match (&old, &old_receipt) {
            (None, None) => {}
            (Some(binary), Some(proof)) => {
                let (installed, _) = runtime_receipt(proof, binary, &path)?;
                refuse_downgrade(installed, &options.version, path.display())?;
            }
            _ => bail!(
                "Preserving unowned runtime or orphan receipt: {}",
                root.display()
            ),
        }
    }

    let private = match handoff::versioned_home(root)? {
        Some(home) => {
            ensure!(
                !same_path(root, &home.join("bin")),
                "Select the versioned engine, not the management CLI directory"
            );
            true
        }
        _ => false,
    };
    #[cfg(unix)]
    let (install_mode, mode_drift) = {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::Permissions::from_mode(if private { 0o700 } else { 0o755 });
        let drift = crate::fsops::inspect(&path)?
            .is_some_and(|m| m.permissions().mode() & 0o7777 != mode.mode());
        (Some(mode), drift)
    };
    #[cfg(not(unix))]
    let (install_mode, mode_drift) = (None, false);
    plan_notice(
        &options.package,
        root.join("chaldea-runtime.LICENSE"),
        files,
        || {
            Ok(old.is_some()
                && old_receipt
                    .as_ref()
                    .is_some_and(|r| r.starts_with(b"0.40.0 ")))
        },
    )?;
    if private {
        ensure!(
            root.ends_with(options.version.as_str())
                && !binary_changed
                && !receipt_changed
                && !mode_drift
                && !files
                    .iter()
                    .any(|c| c.path == root.join("chaldea-runtime.LICENSE")),
            "Cannot replace a versioned engine; use the verified matching release"
        );
    }
    if binary_changed || mode_drift {
        files.push(Change {
            path,
            old,
            new: Some(bytes),
            install_mode,
            retired_parent: None,
        });
    }
    if receipt_changed {
        files.push(Change {
            path: marker,
            old: old_receipt,
            new: Some(receipt),
            install_mode: None,
            retired_parent: None,
        });
    }
    if let Some(approved) = &binding {
        let worktree = &approved.config.worktree;
        handoff::ensure_engine_scope(root, worktree)?;
        ensure!(
            crate::fsops::contains_directory(worktree, &options.project)?,
            "--project must be inside the approved workflow worktree"
        );
        let path = handoff::binding_path(root, worktree)?;
        let old = handoff::read_receipt(&path)?;
        if let Some(bytes) = &old {
            let previous = handoff::decode(bytes)
                .with_context(|| format!("Invalid workflow receipt: {}", path.display()))?;
            ensure!(
                valid_version(&previous.version)
                    && previous.host == approved.host
                    && previous.config.worktree == *worktree,
                "Preserving foreign workflow receipt: {}",
                path.display()
            );
            refuse_downgrade(&previous.version, &options.version, path.display())?;
        }
        let new = handoff::encode(approved)?;
        if private {
            ensure!(
                old.as_ref().is_none_or(|bytes| bytes == &new),
                "Preserve the active engine registration until separate host reconciliation"
            );
        }
        if old.as_ref() != Some(&new) {
            files.push(Change {
                path,
                old,
                new: Some(new),
                #[cfg(unix)]
                install_mode: Some(std::os::unix::fs::PermissionsExt::from_mode(0o600)),
                #[cfg(not(unix))]
                install_mode: None,
                retired_parent: None,
            });
        }
    }
    Ok(binding)
}

// v0.12.0 shipped Python in the source package, never under portable skill roots.
pub fn plan_python_cleanup(
    pinned: &crate::fsops::PinnedDir,
    version: &str,
    files: &mut Vec<Change>,
) -> Result<()> {
    let root = &pinned.path;
    refuse_downgrade("0.12.0", version, root.display())?;
    let matches = |bytes: &[u8], digest: &str| {
        if format!("{:x}", Sha256::digest(bytes)) == digest {
            return true;
        }
        // A Windows checkout may have converted every LF to CRLF.
        bytes.contains(&b'\r')
            && bytes
                .iter()
                .enumerate()
                .all(|(i, b)| *b != b'\n' || (i > 0 && bytes[i - 1] == b'\r'))
            && std::str::from_utf8(bytes)
                .is_ok_and(|s| format!("{:x}", Sha256::digest(s.replace("\r\n", "\n"))) == digest)
    };
    ensure!(
        std::str::from_utf8(&pinned.read(&root.join("VERSION"))?)?.trim() == "0.12.0"
            && matches(
                &pinned
                    .child(Path::new("skills"))?
                    .read(&root.join("skills/catalog.json"))?,
                "c93c9751042c6615270b87865ccb0a1b695e2301797d8a1d22085abed15eb108"
            ),
        "Unrecognized Chaldea v0.12.0 Python package: {}",
        root.display()
    );
    for line in include_str!("python-0.12.0.sha256").lines() {
        let (digest, relative) = line.split_once("  ").unwrap();
        let path = root.join(relative);
        if crate::fsops::inspect(&path)?.is_none() {
            continue;
        }
        let parent = pinned.child(Path::new(relative).parent().unwrap())?;
        let bytes = parent.read(&path)?;
        ensure!(
            matches(&bytes, digest),
            "Modified legacy script; preserving package: {}",
            path.display()
        );
        files.push(Change {
            path,
            old: Some(bytes),
            new: None,
            install_mode: None,
            retired_parent: Some(parent),
        });
    }
    Ok(())
}

pub fn plan_files(options: &Options) -> Result<Vec<Change>> {
    if options.skills.is_none() {
        let original = read_file(&options.project.join("AGENTS.md"))?.unwrap_or_default();
        managed_block(std::str::from_utf8(&original)?, &options.version)?;
        return Ok(Vec::new());
    }
    // Selection::prepare verifies this exact package and launcher on every plan,
    // including the locked re-plan. Never infer provenance from a file in --from.
    let installed = options
        .selection
        .as_ref()
        .and_then(|s| s.home.as_ref())
        .filter(|home| options.package == home.join("packages").join(&options.version))
        .map(|_| options.version.as_str());
    let bytes = required(&options.package.join("skills/catalog.json"))?;
    let inventory = catalog(&bytes, installed)?;
    if let Some(source) = options
        .selection
        .as_ref()
        .and_then(|s| s.local_source.as_ref())
    {
        let supplied = required(&source.join("skills/catalog.json"))?;
        ensure!(
            catalog(&supplied, None)? == inventory,
            "Conflicting skill inventories for {} at {source:?} and {:?}; use a distinct release version",
            options.version,
            options.package
        );
    }
    plan_catalog(options, &inventory)
}

pub(crate) fn plan_catalog(options: &Options, data: &Value) -> Result<Vec<Change>> {
    let Options {
        package,
        version,
        project,
        ..
    } = options;
    let agents = project.join("AGENTS.md");
    let root = options.skills.as_ref().unwrap();
    let names: Vec<_> = data["skills"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap())
        .collect();
    let name_set: HashSet<_> = names.iter().copied().collect();
    let sources = package.join("skills");
    if names.len() != COUNT {
        for entry in CATALOG["skills"].as_array().unwrap() {
            let name = entry.as_str().unwrap();
            if !name_set.contains(name) {
                ensure!(
                    crate::fsops::inspect(&root.join(format!("chal-{name}/SKILL.md")))?.is_none(),
                    "Mixed inventories: chal-{name} is not part of the selected {version} release"
                );
            }
        }
    }
    let mut files = Vec::with_capacity(names.len());
    let mut source_paths = Vec::with_capacity(names.len() + 2);
    source_paths.push(package.join("LICENSE"));
    for &name in &names {
        let path = sources.join(name).join("SKILL.md");
        let bytes = required(&path)?;
        ensure!(
            skill_header(&bytes, name, Some(version)).is_some(),
            "Source frontmatter/ownership/VERSION mismatch: {name}"
        );
        source_paths.push(path);
        files.push((name, portable(&bytes, name, &name_set)));
    }
    let license_path = sources.join("respond/LICENSE");
    let license = required(&license_path)?;
    source_paths.push(license_path);
    let is_source = |path: &Path| source_paths.iter().any(|source| same_path(path, source));
    ensure!(
        !is_source(&agents),
        "A source file cannot be the AGENTS destination."
    );
    let original = read_file(&agents)?;
    let template = String::from_utf8(required(&package.join("templates/portable-block.md"))?)?;
    let mut snippet = template
        .replace("{version}", version)
        .replace("{skill_root}", &serde_json::to_string(root)?);
    crate::management::annotate(options, original.as_deref(), &mut snippet)?;
    if options.workflow_host.is_some() {
        const HINT: &str = "Workflow engine hint (JSON path):";
        let executable = options.runtime.as_ref().unwrap().path.join(RUNTIME);
        for path in [root, &executable] {
            let path = path.to_str().context("Invalid workflow routing path")?;
            ensure!(
                !path.contains("<!--")
                    && !path.contains("-->")
                    && !path
                        .chars()
                        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')),
                "Unsafe workflow routing path"
            );
        }
        let end = snippet
            .find(END)
            .context("Missing managed AGENTS end marker")?;
        ensure!(
            snippet[..end].ends_with('\n')
                && !snippet.contains(HINT)
                && snippet
                    .lines()
                    .any(|line| line.strip_prefix("Chaldea version: ") == Some(version.as_str())),
            "Invalid workflow routing template"
        );
        snippet.insert_str(
            end,
            &format!("{HINT} {}.\n", serde_json::to_string(&executable)?),
        );
        ensure!(
            snippet.trim_end_matches(['\r', '\n']).len() <= 4500,
            "Workflow routing block exceeds 4500 bytes"
        );
    }
    ensure!(
        managed_block(&snippet, version)? == Some(0..snippet.len()) && snippet.ends_with('\n'),
        "Invalid portable block template."
    );
    let expected = merge_agents(
        std::str::from_utf8(original.as_deref().unwrap_or_default())?,
        version,
        &snippet,
    )?;
    let mut drift = Vec::new();
    let notice = root.join("chal-run/LICENSE");
    ensure!(
        !same_path(&notice, &agents) && !is_source(&notice),
        "A source/AGENTS path cannot be an install destination: {}",
        notice.display()
    );
    plan_notice(package, notice, &mut drift, || {
        Ok(read_file(&root.join("chal-run/SKILL.md"))?
            .and_then(|bytes| skill_header(&bytes, "chal-run", None))
            .as_deref()
            == Some("0.40.0"))
    })?;
    let mut add = |path, old, new| {
        if old != new {
            drift.push(Change {
                path,
                old,
                new,
                install_mode: None,
                retired_parent: None,
            });
        }
    };
    let mut license = Some(license);
    for (name, bytes) in files {
        let installed = format!("chal-{name}");
        let directory = root.join(&installed);
        let skill = directory.join("SKILL.md");
        let old = read_file(&skill)?;
        if let Some(content) = &old {
            let installed_version = skill_header(content, &installed, None).with_context(|| {
                format!("Preserving an unowned same-name skill: {}", skill.display())
            })?;
            refuse_downgrade(&installed_version, version, skill.display())?;
        }
        let owned = old.is_some();
        ensure!(
            !same_path(&skill, &agents) && !is_source(&skill),
            "A source/AGENTS path cannot be an install destination: {}",
            skill.display()
        );
        add(skill, old, Some(bytes));
        if name == "respond" {
            let path = directory.join("LICENSE");
            ensure!(
                !same_path(&path, &agents) && !is_source(&path),
                "A source/AGENTS path cannot be an install destination: {}",
                path.display()
            );
            let old = read_file(&path)?;
            ensure!(
                old.is_none() || owned,
                "Preserving an unowned LICENSE: {}",
                path.display()
            );
            add(path, old, license.take());
        }
    }
    for (legacy, canonical) in data["legacy"].as_object().unwrap() {
        let directory = root.join(legacy);
        let skill = directory.join("SKILL.md");
        let old = read_file(&skill)?;
        let license = directory.join("LICENSE");
        let prior_license = if canonical == "respond" {
            read_file(&license)?
        } else {
            None
        };
        if let Some(installed) = old
            .as_deref()
            .and_then(|bytes| skill_header(bytes, legacy, None))
        {
            refuse_downgrade(&installed, version, skill.display())?;
            add(skill, old, None);
            if prior_license.is_some() {
                add(license, prior_license, None);
            }
        }
    }
    add(agents.clone(), original, Some(expected));
    if root
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("portable"))
        && crate::fsops::inspect(&root.parent().unwrap().join(".chaldea-origin"))?.is_some()
    {
        ensure!(
            drift.iter().all(|c| c.path == agents),
            "Cannot repair a shared release from a project"
        );
    }
    Ok(drift)
}
