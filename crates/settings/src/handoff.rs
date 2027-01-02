//! Private installation evidence shared by the installer and the supervisor.
//! The caller authenticates the package and controls these directories. A digest
//! detects drift; neither a checkout nor a receipt can authorize execution.
use crate::policy_parser::{policy_from_bytes, RuntimePolicy};
use crate::storage;
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::{fs, io};

pub use crate::storage::{
    create_private_receipt, open_regular, read as read_receipt, read_private_receipt,
    validate_path as validate_local_path,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub worktree: PathBuf,
    pub budget_turns: i64,
    pub budget_usd: f64,
    pub budget_retries: i64,
    pub deadline_secs: i64,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "root"
    )]
    pub settings_global: Option<PathBuf>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "root"
    )]
    pub settings_host: Option<PathBuf>,
}

// Omission means no preferences; explicit null must not drop a constraint.
fn root<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<PathBuf>, D::Error> {
    PathBuf::deserialize(d).map(Some)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub version: String,
    pub host: PathBuf,
    pub runtime_sha256: String,
    pub policy_sha256: String,
    pub config: Config,
}

fn required(path: &Path) -> Result<Vec<u8>> {
    storage::read(path)?.with_context(|| format!("Missing workflow input: {}", path.display()))
}

fn directory(path: &Path) -> Result<PathBuf> {
    storage::check_directory(path)
        .with_context(|| format!("Unsafe directory: {}", path.display()))?;
    Ok(path.canonicalize()?)
}

pub fn disjoint(a: &Path, b: &Path) -> Result<()> {
    let (a, b) = (directory(a)?, directory(b)?);
    ensure!(
        !a.starts_with(&b) && !b.starts_with(&a),
        "Workflow directories must be separate: {} and {}",
        a.display(),
        b.display()
    );
    Ok(())
}

fn binding_name(tree: &Path) -> String {
    let id = Sha256::digest(tree.as_os_str().as_encoded_bytes());
    format!("chaldea-workflow-{id:x}.json")
}

pub fn binding_path(bin: &Path, worktree: &Path) -> Result<PathBuf> {
    // Unregistered Unix worktrees need not follow portable settings naming rules.
    Ok(bin.join(binding_name(&worktree.canonicalize()?)))
}

pub fn valid_version(version: &str) -> bool {
    let mut parts = version.split('.');
    (0..3).all(|_| {
        parts.next().is_some_and(|s| {
            !s.is_empty()
                && (s == "0" || !s.starts_with('0'))
                && s.bytes().all(|b| b.is_ascii_digit())
        })
    }) && parts.next().is_none()
}

/// Only these layouts share a registration namespace. Never search arbitrary ancestors.
pub fn managed_home(bin: &Path) -> Option<&Path> {
    let parent = bin.parent()?;
    let name = bin.file_name()?;
    let named = |part: &std::ffi::OsStr, expected: &str| {
        part == expected
            || cfg!(any(windows, target_os = "macos")) && part.eq_ignore_ascii_case(expected)
    };
    if named(name, "bin") {
        Some(parent)
    } else if named(parent.file_name()?, "engines") && valid_version(name.to_str()?) {
        parent.parent()
    } else {
        None
    }
}

// A standalone bin may have unrelated siblings named packages or engines.
// Look for Chaldea evidence, including a surviving receipt after a partial loss.
pub fn versioned_home(bin: &Path) -> Result<Option<&Path>> {
    let Some(home) = managed_home(bin) else {
        return Ok(None);
    };
    let present = |path: &Path| match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    };
    if !bin.file_name().unwrap().eq_ignore_ascii_case("bin")
        || present(&bin.join(format!("chaldea{}", std::env::consts::EXE_SUFFIX)))?
    {
        return Ok(Some(home));
    }
    for (folder, marker) in [
        ("packages", ".chaldea-origin"),
        ("engines", "chaldea-runtime.sha256"),
    ] {
        let root = home.join(folder);
        if !present(&root)? || fs::symlink_metadata(&root)?.is_file() {
            continue;
        }
        storage::check_directory(&root)?;
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            if entry.file_name().to_str().is_some_and(valid_version) {
                let path = entry.path();
                if entry.file_type()?.is_file() {
                    continue;
                }
                storage::check_directory(&path)?;
                if present(&path.join(marker))? {
                    return Ok(Some(home));
                }
            }
        }
    }
    Ok(None)
}

// A registration holds the worktree even if its engine or host needs repair.
// Do not execute, hash or require the *current* version of a sibling runtime.
fn registration(home: &Path, worktree: &Path) -> Result<Option<(PathBuf, Binding)>> {
    let tree = worktree.canonicalize()?;
    let name = binding_name(&tree);
    let mut found = None;
    let mut inspect = |bin: PathBuf, version: Option<&str>| -> Result<()> {
        let path = bin.join(&name);
        if let Some(bytes) = storage::read(&path)
            .with_context(|| format!("Unreadable workflow registration: {}", path.display()))?
        {
            let binding = decode(&bytes)
                .with_context(|| format!("Invalid workflow registration: {}", path.display()))?;
            ensure!(
                valid_version(&binding.version)
                    && version.is_none_or(|v| v == binding.version)
                    && directory(&binding.config.worktree)? == tree,
                "Wrong workflow registration: {}",
                path.display()
            );
            ensure!(found.is_none(), "Multiple workflow engine registrations");
            found = Some((bin, binding));
        }
        Ok(())
    };
    inspect(home.join("bin"), None)?;
    let engines = home.join("engines");
    if fs::symlink_metadata(&engines).is_ok_and(|m| m.is_file()) {
        return Ok(found);
    }
    if let Err(error) = storage::check_directory(&engines) {
        if error.downcast_ref::<io::Error>().map(io::Error::kind) == Some(io::ErrorKind::NotFound) {
            return Ok(found);
        }
        return Err(error).context("Unsafe workflow engines directory");
    }
    for entry in fs::read_dir(engines)? {
        let entry = entry?;
        if let Some(version) = entry.file_name().to_str().filter(|v| valid_version(v)) {
            if entry.file_type()?.is_file() {
                continue;
            }
            inspect(entry.path(), Some(version))?;
        }
    }
    Ok(found)
}

/// Read-only discovery for selection checks, including older registrations.
pub fn registered_engine(home: &Path, worktree: &Path) -> Result<Option<PathBuf>> {
    Ok(registration(home, worktree)?.map(|(bin, _)| bin))
}

/// Read the receipt without accepting another engine's registration as our own.
pub fn scoped_binding(bin: &Path, worktree: &Path) -> Result<Option<Binding>> {
    let Some(home) = managed_home(bin) else {
        return storage::read(&binding_path(bin, worktree)?)?
            .as_deref()
            .map(decode)
            .transpose();
    };
    let Some((owner, binding)) = registration(home, worktree)? else {
        return Ok(None);
    };
    ensure!(
        owner == bin || directory(&owner)? == directory(bin)?,
        "Worktree registered with a different workflow engine: {}",
        owner.display()
    );
    Ok(Some(binding))
}

/// Recheck under the installer's shared home lock before publishing a receipt.
pub fn ensure_engine_scope(bin: &Path, worktree: &Path) -> Result<()> {
    if managed_home(bin).is_some() {
        scoped_binding(bin, worktree)?;
    }
    Ok(())
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn approved_policy(binding: &Binding, tier: &str) -> Result<RuntimePolicy> {
    let bytes = required(&binding.host.join("AGENTS.md"))?;
    ensure!(
        digest(&bytes) == binding.policy_sha256,
        "Workflow policy changed"
    );
    let policy = policy_from_bytes(&bytes, tier)?;
    ensure!(
        policy.approval == "auto",
        "Workflow requires approval: auto"
    );
    Ok(policy)
}

pub fn prepare(host: &Path, runtime_sha256: &str) -> Result<Binding> {
    let bytes = required(&host.join("workflow.json"))?;
    ensure!(
        bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{'),
        "Expected workflow object"
    );
    let config: Config = serde_json::from_slice(&bytes)?;
    ensure!(
        config.budget_turns > 0
            && config.budget_retries >= 0
            && config.budget_usd.is_finite()
            && config.budget_usd > 0.0
            && (1..=365 * 86400).contains(&config.deadline_secs),
        "Invalid workflow limits"
    );
    disjoint(host, &config.worktree)?;
    // Registration and discovery check the marker without running checkout commands.
    let marker = config.worktree.join(".git");
    if marker.is_dir() {
        storage::check_directory(&marker)?;
    } else {
        let gitfile = required(&marker).context("Expected a Git worktree root")?;
        ensure!(
            gitfile
                .strip_prefix(b"gitdir: ")
                .is_some_and(|path| path.iter().any(|b| !b.is_ascii_whitespace())),
            "Invalid Git worktree marker"
        );
    }
    storage::check_directory(&host.join("plans"))?;
    storage::check_directory(&host.join("state"))?;
    match (&config.settings_global, &config.settings_host) {
        (Some(global), Some(machine)) => {
            disjoint(global, machine)?;
            for root in [global, machine] {
                disjoint(root, host)?;
                disjoint(root, &config.worktree)?;
            }
        }
        (None, None) => (),
        _ => anyhow::bail!("Workflow settings require both roots"),
    }
    let policy = required(&host.join("AGENTS.md"))?;
    ensure!(
        policy_from_bytes(&policy, "standard")?.approval == "auto",
        "Workflow requires approval: auto"
    );
    Ok(Binding {
        version: env!("CARGO_PKG_VERSION").into(),
        host: host.into(),
        runtime_sha256: runtime_sha256.into(),
        policy_sha256: digest(&policy),
        config,
    })
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt<T> {
    chaldea_workflow_v1: T,
    sha256: String,
}

pub fn encode(binding: &Binding) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec(&Receipt {
        chaldea_workflow_v1: binding,
        sha256: digest(&serde_json::to_vec(binding)?),
    })?;
    ensure!(bytes.len() <= 64 * 1024, "Workflow receipt exceeds 64 KiB");
    Ok(bytes)
}

pub fn decode(bytes: &[u8]) -> Result<Binding> {
    let receipt: Receipt<Binding> = serde_json::from_slice(bytes)?;
    let binding = receipt.chaldea_workflow_v1;
    ensure!(encode(&binding)? == bytes, "Modified workflow receipt");
    Ok(binding)
}

pub fn load(bin: &Path, worktree: &Path) -> Result<Binding> {
    let binding = load_for_archive(bin, worktree)?;
    ensure!(
        binding.version == env!("CARGO_PKG_VERSION"),
        "Stale workflow binding; reconcile the approved installation"
    );
    Ok(binding)
}

/// Authenticate a previous engine for cancellation accounting, never for launch.
pub fn load_for_archive(bin: &Path, worktree: &Path) -> Result<Binding> {
    disjoint(bin, worktree)?;
    let binding = scoped_binding(bin, worktree)?.context("Missing workflow registration")?;
    ensure!(
        directory(&binding.config.worktree)? == directory(worktree)?,
        "Wrong workflow worktree"
    );
    for dir in std::iter::once(&binding.host)
        .chain(&binding.config.settings_global)
        .chain(&binding.config.settings_host)
    {
        disjoint(bin, dir)?;
    }
    let runtime = bin.join(format!("chaldea-runtime{}", std::env::consts::EXE_SUFFIX));
    let mut hasher = Sha256::new();
    std::io::copy(&mut storage::open_regular(&runtime)?, &mut hasher)?;
    let hash = format!("{:x}", hasher.finalize());
    ensure!(valid_version(&binding.version), "Invalid engine version");
    let expected = format!("{} {hash}\n", binding.version);
    ensure!(
        required(&bin.join("chaldea-runtime.sha256"))? == expected.as_bytes(),
        "Installed runtime changed"
    );
    let mut current = prepare(&binding.host, &hash)?;
    current.version.clone_from(&binding.version);
    ensure!(
        binding == current,
        "Stale workflow binding; reconcile the approved installation"
    );
    Ok(binding)
}
