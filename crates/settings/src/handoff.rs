//! Private installation evidence shared by the installer and the supervisor.
//! The caller authenticates the package and controls these directories. A digest
//! detects drift; neither a checkout nor a receipt can authorize execution.
use crate::policy_parser::{policy_from_bytes, RuntimePolicy};
use crate::storage;
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub use crate::storage::{open_regular, read as read_receipt};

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

pub fn binding_path(bin: &Path, worktree: &Path) -> Result<PathBuf> {
    // Unregistered Unix worktrees need not follow portable settings naming rules.
    let tree = worktree.canonicalize()?;
    let id = Sha256::digest(tree.as_os_str().as_encoded_bytes());
    Ok(bin.join(format!("chaldea-workflow-{id:x}.json")))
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
    disjoint(bin, worktree)?;
    let binding = decode(&required(&binding_path(bin, worktree)?)?)?;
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
    let expected = format!("{} {hash}\n", env!("CARGO_PKG_VERSION"));
    ensure!(
        required(&bin.join("chaldea-runtime.sha256"))? == expected.as_bytes(),
        "Installed runtime changed"
    );
    ensure!(
        binding == prepare(&binding.host, &hash)?,
        "Stale workflow binding; reconcile the approved installation"
    );
    Ok(binding)
}
