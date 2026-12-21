//! A release is published once. Its private origin binds the canonical assets,
//! portable rendering, optional engine and launcher; it is not a trust anchor
//! for an unauthenticated download. No project selection lives here.
use crate::fsops::{contains_directory, inspect, update_if_unchanged, PinnedDir};
use crate::package::{self, RECEIPT, RUNTIME};
use crate::{Options, LOCKS};
use anyhow::{bail, ensure, Context, Result};
use chaldea_settings::handoff;
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::env::consts::EXE_SUFFIX;
use std::fs::{self, Permissions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const ORIGIN: &str = ".chaldea-origin";
const NOTICE: &str = "chaldea-runtime.LICENSE";
type Files = BTreeMap<String, Vec<u8>>;

fn launcher(home: &Path) -> PathBuf {
    home.join("bin").join(format!("chaldea{EXE_SUFFIX}"))
}

fn directory(path: &Path) -> Result<bool> {
    let Some(info) = inspect(path)? else {
        return Ok(false);
    };
    ensure!(info.is_dir(), "Not a directory: {}", path.display());
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid has no preconditions.
        ensure!(
            info.uid() == unsafe { libc::geteuid() } && info.mode() & 0o022 == 0,
            "Chaldea needs a private, user-owned directory: {}",
            path.display()
        );
    }
    Ok(true)
}

pub(super) fn check_home(home: &Path) -> Result<()> {
    ensure!(
        home.is_absolute() && home.file_name().is_some(),
        "Expected an absolute, non-root Chaldea home"
    );
    // The shared receipt reader validates every component (including Windows
    // devices, streams and aliases) even when the destination does not exist.
    handoff::read_receipt(&home.join("packages").join(VERSION).join(ORIGIN))?;
    if directory(home)? {
        for name in ["bin", "packages", "engines"] {
            directory(&home.join(name))?;
        }
    }
    Ok(())
}

pub(super) fn versions(home: &Path) -> Result<Vec<String>> {
    check_home(home)?;
    let mut versions = Vec::new();
    for kind in ["packages", "engines"] {
        let root = home.join(kind);
        if inspect(&root)?.is_none() {
            continue;
        }
        for entry in fs::read_dir(&root)? {
            let entry = entry?;
            let name = entry.file_name();
            let version = name.to_str().context("Invalid release directory name")?;
            ensure!(
                handoff::valid_version(version) && directory(&entry.path())?,
                "Invalid release directory: {}",
                entry.path().display()
            );
            if kind == "packages" {
                versions.push(version.to_owned());
            } else {
                ensure!(
                    versions.iter().any(|v| v == version),
                    "Orphan Chaldea engine {version}"
                );
            }
        }
    }
    versions.sort_unstable_by(|a, b| package::compare_versions(a, b));
    Ok(versions)
}

fn read(path: &Path) -> Result<Vec<u8>> {
    let mut file = handoff::open_regular(path).with_context(|| path.display().to_string())?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    ensure!(
        !bytes.iter().all(u8::is_ascii_whitespace),
        "Empty package file: {}",
        path.display()
    );
    Ok(bytes)
}

fn executable_hash(path: &Path) -> Result<String> {
    let mut file = handoff::open_regular(path).with_context(|| path.display().to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            file.metadata()?.mode() & 0o7777 == 0o700,
            "Unsafe executable permissions: {}",
            path.display()
        );
    }
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

fn assets(source: &Path, version: &str) -> Result<Files> {
    let mut files = Files::new();
    for name in [
        "VERSION",
        "LICENSE",
        "skills/catalog.json",
        "skills/respond/LICENSE",
        "templates/portable-block.md",
    ] {
        files.insert(name.into(), read(&source.join(name))?);
    }
    ensure!(
        std::str::from_utf8(&files["VERSION"])?.trim() == version,
        "Package VERSION must match {version}"
    );
    let template = std::str::from_utf8(&files["templates/portable-block.md"])?;
    ensure!(
        template.contains("Chaldea version: {version}") && template.contains("{skill_root}"),
        "Invalid portable routing template"
    );
    let catalog = package::catalog(source)?;
    for name in catalog["skills"].as_array().unwrap() {
        let path = format!("skills/{}/SKILL.md", name.as_str().unwrap());
        let content = read(&source.join(&path))?;
        files.insert(path, content);
    }

    // Parse against an existing directory, then point the read-only planner at
    // an absent project. Even --check needs neither a tempdir nor real AGENTS.
    let project = source.join(".chaldea-render");
    let skills = project.join("portable");
    ensure!(inspect(&project)?.is_none(), "Occupied rendering path");
    let mut options = Options::parse(
        source,
        [
            "--project".into(),
            source.as_os_str().to_owned(),
            "--skills-dir".into(),
            skills.as_os_str().to_owned(),
            "--check".into(),
        ],
    )?;
    options.project = project.clone();
    let agents = project.join("AGENTS.md");
    ensure!(options.version == version, "Package VERSION changed");
    for change in package::plan_files(&options)? {
        ensure!(change.old.is_none(), "Rendering destination changed");
        if change.path != agents {
            let relative = change.path.strip_prefix(&project)?;
            let name = relative
                .to_str()
                .unwrap()
                .replace(std::path::MAIN_SEPARATOR, "/");
            files.insert(name, change.new.context("Unexpected portable deletion")?);
        }
    }
    ensure!(
        files.len() == 2 * package::COUNT + 7 && inspect(&project)?.is_none(),
        "Incomplete portable release"
    );
    Ok(files)
}

fn engine(source: &Path, installer: &[u8], license: &[u8]) -> Result<Files> {
    let bin = source.join("bin");
    let launcher = bin.join(format!("chaldea-install{EXE_SUFFIX}"));
    // Cargo output can mix revisions. Only an approved platform package binds
    // both binaries to a release; an unpackaged source tree supplies skills only.
    if inspect(&launcher)?.is_none()
        && inspect(&bin.join(RUNTIME))?.is_none()
        && inspect(&bin.join(RECEIPT))?.is_none()
    {
        return Ok(Files::new());
    }
    ensure!(
        read(&launcher)? == installer,
        "Use the matching verified installer from the supplied package"
    );
    let binary = read(&bin.join(RUNTIME))?;
    let receipt = format!("{VERSION} {:x}\n", Sha256::digest(&binary)).into_bytes();
    ensure!(
        read(&bin.join(RECEIPT))? == receipt,
        "Invalid runtime receipt or package VERSION"
    );
    Ok(Files::from([
        (RUNTIME.into(), binary),
        (RECEIPT.into(), receipt),
        (NOTICE.into(), license.to_owned()),
    ]))
}

fn origin(files: &Files, engine: Option<&[u8]>, launcher: &str) -> Vec<u8> {
    let mut hash = Sha256::new();
    hash.update(launcher);
    for (path, bytes) in files {
        hash.update(path);
        hash.update([0]);
        hash.update(Sha256::digest(bytes));
    }
    if let Some(receipt) = engine {
        hash.update(receipt);
    }
    format!("chaldea-v1 {launcher} {:x}\n", hash.finalize()).into_bytes()
}

fn directories(files: &Files) -> BTreeSet<&Path> {
    files
        .keys()
        .flat_map(|name| Path::new(name).ancestors().skip(1))
        .collect()
}

// Never descend into an unexpected entry, even an empty directory or a link.
fn layout(root: &Path, files: &Files) -> Result<()> {
    let dirs = directories(files);
    for dir in &dirs {
        let parent = root.join(dir);
        ensure!(directory(&parent)?, "Missing {}", parent.display());
        for entry in fs::read_dir(parent)? {
            let path = dir.join(entry?.file_name());
            let name = path
                .to_str()
                .context("Invalid package path")?
                .replace(std::path::MAIN_SEPARATOR, "/");
            ensure!(
                dirs.contains(path.as_path()) || files.contains_key(&name),
                "Unexpected package entry: {}",
                root.join(path).display()
            );
        }
    }
    Ok(())
}

// Registrations and their installer backups are separate from the immutable
// payload. Their worktrees need not still exist; discovery checks identity.
fn registration_name(name: &str) -> bool {
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"^chaldea-workflow-[a-f0-9]{64}\.json",
            r"(?:\.bak-[0-9]{8}T[0-9]{6}\.[0-9]{6}Z-[a-f0-9]{8})?$"
        ))
        .unwrap()
    });
    NAME.is_match(name)
}

fn verify_release(home: &Path, version: &str) -> Result<Vec<u8>> {
    let root = home.join("packages").join(version);
    let mut files = assets(&root, version)?;
    let bin = home.join("engines").join(version);
    let engine = if directory(&bin)? {
        let hash = executable_hash(&bin.join(RUNTIME))?;
        let receipt = read(&bin.join(RECEIPT))?;
        ensure!(
            receipt == format!("{version} {hash}\n").as_bytes()
                && read(&bin.join(NOTICE))? == files["LICENSE"],
            "Modified Chaldea engine {version}"
        );
        for entry in fs::read_dir(&bin)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_str().context("Invalid engine entry")?;
            if !matches!(name, RUNTIME | RECEIPT | NOTICE) {
                ensure!(registration_name(name), "Unexpected engine entry: {name}");
                let bytes =
                    handoff::read_receipt(&entry.path())?.context("Missing registration")?;
                let binding = handoff::decode(&bytes)?;
                ensure!(
                    binding.version == version && binding.runtime_sha256 == hash,
                    "Mismatched engine registration: {name}"
                );
            }
        }
        Some(receipt)
    } else {
        None
    };
    let proof = read(&root.join(ORIGIN))?;
    let launcher = launcher_digest(&proof)?;
    ensure!(
        proof == origin(&files, engine.as_deref(), launcher),
        "Modified immutable Chaldea package {version}"
    );
    for (path, bytes) in &files {
        if path.starts_with("portable/") {
            ensure!(read(&root.join(path))? == *bytes, "Modified {path}");
        }
    }
    files.insert(ORIGIN.into(), proof);
    layout(&root, &files)?;
    Ok(files.remove(ORIGIN).unwrap())
}

fn launcher_digest(proof: &[u8]) -> Result<&str> {
    std::str::from_utf8(proof)?
        .split(' ')
        .nth(1)
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .context("Invalid Chaldea origin")
}

pub(super) fn verify(home: &Path, version: &str) -> Result<()> {
    ensure!(handoff::valid_version(version), "Invalid release version");
    let inventory = versions(home)?;
    let latest = inventory.last().context("Missing Chaldea installation")?;
    if latest != version {
        verify_release(home, version)?;
    }
    ensure!(
        launcher_digest(&verify_release(home, latest)?)? == executable_hash(&launcher(home))?,
        "Modified Chaldea launcher"
    );
    Ok(())
}

fn previous(home: &Path, next: &[u8]) -> Result<Option<Vec<u8>>> {
    let inventory = versions(home)?;
    let Some(latest) = inventory.last() else {
        ensure!(
            inspect(&home.join("bin").join(RUNTIME))?.is_none(),
            "Keep the legacy runtime and its work in place; choose a separate private --home"
        );
        ensure!(
            inspect(&launcher(home))?.is_none(),
            "Preserving unowned Chaldea launcher"
        );
        return Ok(None);
    };
    package::refuse_downgrade(latest, VERSION, home.display())?;
    let proof = verify_release(home, latest)?;
    ensure!(
        launcher_digest(&proof)? == executable_hash(&launcher(home))?,
        "Preserving modified Chaldea launcher"
    );
    ensure!(
        latest != VERSION || proof == next,
        "Conflicting immutable Chaldea release {VERSION}"
    );
    Ok(Some(proof))
}

fn mode(executable: bool) -> Option<Permissions> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        Some(Permissions::from_mode(if executable {
            0o700
        } else {
            0o600
        }))
    }
    #[cfg(not(unix))]
    {
        let _ = executable;
        None
    }
}

fn create(path: &Path, bytes: &[u8], executable: bool, parent: &PinnedDir) -> Result<()> {
    ensure!(
        update_if_unchanged(
            path,
            None,
            Some(bytes),
            mode(executable).as_ref(),
            Some(parent)
        )?,
        "Occupied installation path: {}",
        path.display()
    );
    Ok(())
}

fn publish_tree(parent: &PinnedDir, files: &Files) -> Result<()> {
    parent.check()?;
    let temp = tempfile::tempdir_in(&parent.path)?;
    if let Some(private) = mode(true) {
        fs::set_permissions(temp.path(), private)?;
    }
    for dir in directories(files) {
        if !dir.as_os_str().is_empty() {
            let path = temp.path().join(dir);
            PinnedDir::pin(path.parent().unwrap())?.lock(&path, true)?;
        }
    }
    for (name, bytes) in files {
        let path = temp.path().join(name);
        let dir = PinnedDir::pin(path.parent().unwrap())?;
        create(&path, bytes, name == RUNTIME, &dir)?;
    }
    parent.capture(temp.path(), &parent.path.join(VERSION))?;
    let _ = temp.keep();
    Ok(())
}

fn rollback_tree(parent: &PinnedDir, files: &Files) -> Result<()> {
    let root = parent.child(Path::new(VERSION))?;
    layout(&root.path, files)?;
    for (name, bytes) in files {
        let path = root.path.join(name);
        let parent = PinnedDir::pin(path.parent().unwrap())?;
        ensure!(
            update_if_unchanged(&path, Some(bytes), None, None, Some(&parent))?,
            "Preserving concurrent change: {}",
            path.display()
        );
    }
    drop(root);
    for dir in directories(files).into_iter().rev() {
        let path = parent.path.join(VERSION).join(dir);
        inspect(&path)?;
        fs::remove_dir(path)?;
    }
    Ok(())
}

fn apply(
    home: &PinnedDir,
    files: &Files,
    engine: &Files,
    installer: &[u8],
    old: Option<&[u8]>,
    out: &mut dyn Write,
) -> Result<()> {
    let bin = home.child(Path::new("bin"))?;
    let path = launcher(&home.path);
    let backup = path.with_file_name(format!("chaldea.bak-{:016x}", getrandom::u64()?));
    let mut captured = false;
    let mut installed = false;
    let mut published = Vec::new();
    let result = (|| -> Result<()> {
        for (name, tree) in [("engines", engine), ("packages", files)] {
            if !tree.is_empty() {
                let parent = home.child(Path::new(name))?;
                publish_tree(&parent, tree)?;
                published.push((parent, tree));
            }
        }
        if let Some(proof) = old {
            bin.capture(&path, &backup)?;
            captured = true;
            ensure!(
                executable_hash(&backup)? == launcher_digest(proof)?,
                "Chaldea launcher changed during upgrade"
            );
            writeln!(out, "BACKUP: {}", backup.display())?;
        }
        create(&path, installer, true, &bin)?;
        installed = true;
        ensure!(
            verify_release(&home.path, VERSION)? == files[ORIGIN]
                && executable_hash(&path)? == launcher_digest(&files[ORIGIN])?,
            "Published release changed during installation"
        );
        home.check()?;
        writeln!(
            out,
            "PASS: published Chaldea {VERSION} at {}",
            home.path.display()
        )?;
        Ok(())
    })();
    if let Err(error) = result {
        let mut failures = Vec::new();
        let mut undo = |step: Result<()>| {
            if let Err(error) = step {
                failures.push(format!("{error:#}"));
            }
        };
        if installed {
            undo((|| {
                ensure!(
                    update_if_unchanged(&path, Some(installer), None, None, Some(&bin))?,
                    "Preserving concurrent launcher change"
                );
                Ok(())
            })());
        }
        if captured {
            undo(
                bin.rename(&backup, &path)
                    .with_context(|| backup.display().to_string()),
            );
        }
        for (dir, tree) in published.into_iter().rev() {
            undo(rollback_tree(&dir, tree));
        }
        ensure!(
            failures.is_empty(),
            "{error:#}; rollback: {}",
            failures.join("; ")
        );
        return Err(error);
    }
    Ok(())
}

pub(super) fn create_home(home: &Path, created: &mut Vec<PathBuf>) -> Result<()> {
    let mut missing = Vec::new();
    for path in home.ancestors() {
        if inspect(path)?.is_some() {
            break;
        }
        missing.push(path);
    }
    for path in missing.into_iter().rev() {
        let parent = PinnedDir::pin(path.parent().unwrap())?;
        parent.lock(path, true)?;
        created.push(path.to_owned());
    }
    Ok(())
}

fn unlocked(home: &Path) -> Result<()> {
    for name in LOCKS {
        ensure!(
            inspect(&home.join(name))?.is_none(),
            "Concurrent installation or stale lock: {}",
            home.join(name).display()
        );
    }
    Ok(())
}

fn locked(root: &PinnedDir, action: impl FnOnce() -> Result<()>) -> Result<()> {
    let mut locks = Vec::new();
    let result = (|| {
        for name in LOCKS {
            let path = root.path.join(name);
            root.lock(&path, true)
                .with_context(|| path.display().to_string())?;
            locks.push(path);
        }
        action()
    })();
    let mut failures = Vec::new();
    for path in locks.into_iter().rev() {
        if let Err(error) = root.lock(&path, false) {
            failures.push(format!("{}: {error}", path.display()));
        }
    }
    if !failures.is_empty() {
        bail!(
            "Installation result {result:?}; cannot release locks: {}",
            failures.join("; ")
        );
    }
    result
}

pub(super) fn publish(home: &Path, source: &Path, check: bool, out: &mut dyn Write) -> Result<u8> {
    publish_approved(home, source, out, |out, contents| {
        if check {
            writeln!(
                out,
                "MISSING: Chaldea {VERSION} ({contents}) at {}",
                home.display()
            )?;
        }
        Ok(!check)
    })
}

pub(super) fn publish_approved(
    home: &Path,
    source: &Path,
    out: &mut dyn Write,
    approve: impl FnOnce(&mut dyn Write, &str) -> Result<bool>,
) -> Result<u8> {
    check_home(home)?;
    let existing = inspect(home)?.map(|_| PinnedDir::pin(home)).transpose()?;
    unlocked(home)?;
    ensure!(
        source.is_absolute()
            && !contains_directory(source, home)?
            && !contains_directory(home, source)?,
        "Package source and Chaldea home must be separate absolute directories"
    );
    let mut files = assets(source, VERSION)?;
    let installer = package::required(&std::env::current_exe()?)?;
    let engine = engine(source, &installer, &files["LICENSE"])?;
    let digest = format!("{:x}", Sha256::digest(&installer));
    let proof = origin(&files, engine.get(RECEIPT).map(Vec::as_slice), &digest);
    let old = previous(home, &proof)?;
    if let Some(root) = &existing {
        root.check()?;
    } else {
        ensure!(
            inspect(home)?.is_none(),
            "Chaldea home appeared during preflight"
        );
    }
    unlocked(home)?;
    if old.as_ref() == Some(&proof) {
        writeln!(out, "UNCHANGED: Chaldea {VERSION} at {}", home.display())?;
        return Ok(0);
    }
    #[cfg(windows)]
    if old.is_some() {
        ensure!(
            !crate::fsops::same_path(
                &launcher(home).canonicalize()?,
                &std::env::current_exe()?.canonicalize()?
            ),
            "Run the new verified installer to upgrade the Windows launcher"
        );
    }
    {
        let contents = if engine.is_empty() {
            "skills only"
        } else {
            "skills and runtime"
        };
        if !approve(out, contents)? {
            return Ok(1);
        }
    }
    files.insert(ORIGIN.into(), proof);
    let mut created = Vec::new();
    let result = (|| -> Result<()> {
        create_home(home, &mut created)?;
        let root = match existing {
            Some(root) => root,
            None => PinnedDir::pin(home)?,
        };
        root.check()?;
        locked(&root, || {
            // Share the legacy installer's bin locks across the first publication.
            let bin = home.join("bin");
            if !directory(&bin)? {
                root.lock(&bin, true)?;
                created.push(bin.clone());
            }
            locked(&PinnedDir::pin(&bin)?, || {
                ensure!(
                    previous(home, &files[ORIGIN])? == old
                        && !contains_directory(source, home)?
                        && !contains_directory(home, source)?,
                    "Chaldea installation changed before publication"
                );
                for name in ["packages", "engines"] {
                    let path = home.join(name);
                    if !(name == "engines" && engine.is_empty()) && !directory(&path)? {
                        root.lock(&path, true)?;
                        created.push(path);
                    }
                }
                apply(&root, &files, &engine, &installer, old.as_deref(), out)
            })
        })
    })();
    if result.is_err() {
        for path in created.into_iter().rev() {
            if inspect(&path).is_ok() {
                let _ = fs::remove_dir(path);
            }
        }
    }
    result?;
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Result<(tempfile::TempDir, PathBuf, PathBuf)> {
        let temp = tempfile::tempdir()?;
        let base = temp.path().canonicalize()?;
        let source = base.join("verified source");
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        for (name, content) in assets(repo, VERSION)? {
            if !name.starts_with("portable/") {
                let path = source.join(name);
                fs::create_dir_all(path.parent().unwrap())?;
                fs::write(path, content)?;
            }
        }
        Ok((temp, source, base.join("private/global")))
    }

    #[test]
    fn publication_is_read_only_on_check_and_refuses_same_version_drift() -> Result<()> {
        let (_temp, source, home) = fixture()?;
        let built = source.join("target/release");
        fs::create_dir_all(&built)?;
        fs::write(built.join(RUNTIME), b"unselected build")?;
        assert!(versions(&home)?.is_empty());
        assert_eq!(publish(&home, &source, true, &mut io::sink())?, 1);
        assert!(!home.parent().unwrap().exists());
        assert_eq!(publish(&home, &source, false, &mut io::sink())?, 0);
        let root = home.join("packages").join(VERSION);
        assert!(!root.join("AGENTS.md").exists());
        assert!(!home.join("engines").exists());
        for (name, original) in [("run", "LICENSE"), ("respond", "skills/respond/LICENSE")] {
            assert_eq!(
                read(&root.join(format!("portable/chal-{name}/LICENSE")))?,
                read(&source.join(original))?
            );
        }
        let skill = root.join("portable/chal-init/SKILL.md");
        let before = fs::metadata(&skill)?.modified()?;
        for check in [true, false] {
            assert_eq!(publish(&home, &source, check, &mut io::sink())?, 0);
        }
        assert_eq!(fs::metadata(&skill)?.modified()?, before);
        fs::write(source.join("LICENSE"), b"conflicting license")?;
        assert!(publish(&home, &source, false, &mut io::sink()).is_err());
        verify(&home, VERSION)?;
        fs::create_dir(root.join("unexpected"))?;
        assert!(verify(&home, VERSION).is_err());
        fs::remove_dir(root.join("unexpected"))?;
        fs::write(&skill, b"unowned edit")?;
        assert!(verify(&home, VERSION).is_err());
        assert_eq!(read(&skill)?, b"unowned edit");
        Ok(())
    }

    #[test]
    fn receipt_binds_engine_bytes_even_if_its_sidecar_is_replaced() -> Result<()> {
        let (_temp, source, home) = fixture()?;
        let bin = source.join("bin");
        fs::create_dir(&bin)?;
        let installer = bin.join(format!("chaldea-install{EXE_SUFFIX}"));
        fs::copy(std::env::current_exe()?, &installer)?;
        let receipt = |bytes: &[u8]| format!("{VERSION} {:x}\n", Sha256::digest(bytes));
        fs::write(bin.join(RUNTIME), b"packaged engine")?;
        fs::write(bin.join(RECEIPT), receipt(b"other"))?;
        assert!(publish(&home, &source, false, &mut io::sink()).is_err());
        assert!(!home.exists());
        fs::write(bin.join(RECEIPT), receipt(b"packaged engine"))?;
        publish(&home, &source, false, &mut io::sink())?;
        let installed = home.join("engines").join(VERSION);
        fs::write(&installer, b"other installer")?;
        assert!(publish(&home, &source, true, &mut io::sink()).is_err());
        fs::copy(std::env::current_exe()?, &installer)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = installed.join(RUNTIME);
            fs::set_permissions(&path, Permissions::from_mode(0o755))?;
            assert!(verify(&home, VERSION).is_err());
            fs::set_permissions(&path, Permissions::from_mode(0o700))?;
            verify(&home, VERSION)?;
        }
        assert_eq!(
            read(&installed.join(NOTICE))?,
            read(&source.join("LICENSE"))?
        );
        fs::write(installed.join(RUNTIME), b"other")?;
        fs::write(installed.join(RECEIPT), receipt(b"other"))?;
        assert!(verify(&home, VERSION).is_err());
        assert!(publish(&home, &source, false, &mut io::sink()).is_err());
        assert_eq!(read(&installed.join(RUNTIME))?, b"other");
        Ok(())
    }

    #[test]
    fn conflicting_roots_locks_and_launchers_are_preserved() -> Result<()> {
        let (_temp, source, home) = fixture()?;
        assert!(publish(&source.join("nested"), &source, true, &mut io::sink()).is_err());
        let alias = source.join("alias");
        fs::hard_link(source.join("VERSION"), &alias)?;
        assert!(publish(&home, &source, false, &mut io::sink()).is_err());
        assert!(!home.exists());
        fs::remove_file(alias)?;
        fs::create_dir_all(home.join("bin"))?;
        for name in LOCKS {
            let lock = home.join(name);
            fs::create_dir(&lock)?;
            assert!(publish(&home, &source, false, &mut io::sink()).is_err());
            fs::remove_dir(lock)?;
        }
        let lock = home.join("bin").join(".chaldea-install.lock");
        let conflict = publish_approved(&home, &source, &mut io::sink(), |_, _| {
            fs::create_dir(&lock)?;
            Ok(true)
        });
        assert!(conflict.is_err() && lock.is_dir() && !launcher(&home).exists());
        fs::remove_dir(lock)?;
        assert!(publish_approved(&home, &source, &mut io::sink(), |_, _| {
            fs::write(home.join("bin").join(RUNTIME), b"won the bin lock")?;
            Ok(true)
        })
        .is_err());
        assert_eq!(read(&home.join("bin").join(RUNTIME))?, b"won the bin lock");
        fs::write(home.join("bin").join(RUNTIME), b"legacy direct engine")?;
        assert!(publish(&home, &source, false, &mut io::sink()).is_err());
        fs::remove_file(home.join("bin").join(RUNTIME))?;
        fs::write(launcher(&home), b"custom launcher")?;
        assert!(publish(&home, &source, false, &mut io::sink()).is_err());
        assert_eq!(read(&launcher(&home))?, b"custom launcher");
        assert!(!home.join("packages").exists());
        Ok(())
    }

    #[test]
    fn late_failure_rolls_back_only_the_new_release_and_restores_launcher() -> Result<()> {
        let (_temp, source, home) = fixture()?;
        let old = "0.0.1";
        let root = home.join("packages").join(old);
        let prior = b"older verified installer";
        fs::create_dir_all(home.join("bin"))?;
        create(
            &launcher(&home),
            prior,
            true,
            &PinnedDir::pin(&home.join("bin"))?,
        )?;
        let mut files = assets(&source, VERSION)?;
        for (name, bytes) in &mut files {
            if name == "VERSION" || name.ends_with("/SKILL.md") {
                *bytes = std::str::from_utf8(bytes)?
                    .replace(VERSION, old)
                    .into_bytes();
            }
        }
        let proof = origin(&files, None, &format!("{:x}", Sha256::digest(prior)));
        files.insert(ORIGIN.into(), proof);
        for (name, bytes) in files {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, bytes)?;
        }
        verify(&home, old)?;
        let project = source.with_file_name("old project");
        fs::create_dir(&project)?;
        let select = |verb: &str, extra: &[&str]| -> Result<u8> {
            let mut args = vec![
                std::ffi::OsString::from(verb),
                "--home".into(),
                home.clone().into_os_string(),
                "--project".into(),
                project.clone().into_os_string(),
                "--yes".into(),
            ];
            args.extend(extra.iter().map(std::ffi::OsString::from));
            crate::run(&source, args, &mut io::sink(), &mut io::sink())
        };
        assert_eq!(select("init", &["--use", "global"])?, 0);
        let before = fs::read(project.join("AGENTS.md"))?;
        let mut full: &mut [u8] = &mut [];
        assert!(publish(&home, &source, false, &mut full).is_err());
        assert_eq!(versions(&home)?, [old]);
        assert_eq!(read(&launcher(&home))?, prior);
        publish(&home, &source, false, &mut io::sink())?;
        assert_eq!(versions(&home)?, [old, VERSION]);
        assert_eq!(fs::read(project.join("AGENTS.md"))?, before);
        assert_eq!(select("update", &["--skip-version", VERSION])?, 0);
        let future = source.with_file_name("newer local release");
        fs::create_dir(&future)?;
        fs::write(future.join("VERSION"), "999.0.0")?;
        assert_eq!(select("update", &["--from", future.to_str().unwrap()])?, 0);
        assert_eq!(fs::read(project.join("AGENTS.md"))?, before);
        assert_eq!(select("update", &["--to", VERSION])?, 0);
        assert_ne!(fs::read(project.join("AGENTS.md"))?, before);
        verify(&home, old)?;
        verify(&home, VERSION)
    }
}
