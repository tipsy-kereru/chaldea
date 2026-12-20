//! Standalone verification. Only an approved, external host profile supplies
//! commands. A checkout contributes a disk identity, never a fallback contract.
mod evidence;

use crate::{
    adapters::resolve_binary,
    criteria::{Change, Inventory},
    disk_gate::{run_guarded_dod, snapshot_worktree, DodResult},
    store::{is_link, resolve_git_common_root, validate_state_dir},
    verification::{CheckKind, Contract},
};
use anyhow::{ensure, Context, Result};
use chaldea_settings::handoff::{open_regular, read_receipt};
use evidence::Run;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    env,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, SystemTime},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    version: u8,
    approved: bool,
    worktree: PathBuf,
    revision: String,
    contract: Contract,
    features: Vec<Feature>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Feature {
    id: String,
    kind: Kind,
    entry: String,
    prerequisites: Vec<String>,
    source: Vec<String>,
    scenarios: Vec<Scenario>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Web,
    Desktop,
    Api,
    Cli,
    Library,
    Concurrency,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scenario {
    id: String,
    check: String,
    evidence: Vec<String>,
}

fn label(s: &str) -> bool {
    !s.trim().is_empty() && !s.chars().any(char::is_control)
}

impl Profile {
    fn requirements(&self, root: &Path) -> Result<Vec<&[String]>> {
        let mut artifacts = vec![&[][..]; self.contract.checks.len()];
        let mut features = BTreeSet::new();
        let mut sources = BTreeSet::new();
        for feature in &self.features {
            ensure!(
                label(&feature.id)
                    && features.insert(&feature.id)
                    && label(&feature.entry)
                    && feature.prerequisites.iter().all(|s| label(s))
                    && !feature.source.is_empty()
                    && !feature.scenarios.is_empty(),
                "Invalid feature map"
            );
            for source in &feature.source {
                ensure!(
                    !source.contains([':', '\\'])
                        && source
                            .split('/')
                            .all(|p| !matches!(p, "" | "." | "..")
                                && !p.eq_ignore_ascii_case(".git")),
                    "Unsafe source reference"
                );
                open_regular(&root.join(source))?;
                sources.insert(source.as_bytes());
            }
            let mut scenarios = BTreeSet::new();
            for s in &feature.scenarios {
                ensure!(label(&s.id) && scenarios.insert(&s.id), "Invalid scenario");
                let index = self
                    .contract
                    .checks
                    .iter()
                    .position(|c| c.id == s.check)
                    .context("Unknown scenario check")?;
                let required: &[&str] = match feature.kind {
                    Kind::Web | Kind::Desktop => &["screenshot", "console", "e2e"],
                    Kind::Api => &["success", "failure"],
                    Kind::Concurrency => &["trace"],
                    Kind::Cli => {
                        ensure!(
                            matches!(
                                self.contract.checks[index].kind,
                                CheckKind::Command | CheckKind::Test | CheckKind::E2e
                            ),
                            "Expected executable CLI scenario"
                        );
                        if s.evidence.is_empty() {
                            &[]
                        } else {
                            &["output"]
                        }
                    }
                    Kind::Library => {
                        ensure!(
                            matches!(
                                self.contract.checks[index].kind,
                                CheckKind::Build | CheckKind::Typecheck | CheckKind::Test
                            ),
                            "Expected library compatibility check"
                        );
                        &[]
                    }
                };
                ensure!(
                    s.evidence.len() == required.len()
                        && required
                            .iter()
                            .all(|key| s.evidence.iter().any(|value| value == key)),
                    "Invalid scenario evidence"
                );
                if !required.is_empty() {
                    ensure!(
                        artifacts[index].is_empty(),
                        "Evidence check reused across scenarios"
                    );
                    artifacts[index] = s.evidence.as_slice();
                }
            }
        }
        if !sources.is_empty() {
            let files = crate::disk_gate::git_command()
                .current_dir(root)
                .args([
                    "ls-files",
                    "-v",
                    "-z",
                    "--cached",
                    "--others",
                    "--exclude-standard",
                ])
                .output()?;
            ensure!(files.status.success(), "Cannot inventory mapped sources");
            for entry in files.stdout.split(|&b| b == 0) {
                // Exclude ignored, skip-worktree and assume-unchanged paths.
                if let [b'H' | b'?', b' ', path @ ..] = entry {
                    sources.remove(path);
                }
            }
            ensure!(sources.is_empty(), "Source not covered by Git revision");
        }
        Ok(artifacts)
    }
}

fn load(path: &Path, root: &Path, common: &Path) -> Result<Profile> {
    ensure!(path.is_absolute(), "Expected absolute profile");
    let parent = path.parent().context("Missing profile directory")?;
    validate_state_dir(parent, &[root, common])?;
    let bytes = read_receipt(path)?.context("Missing profile")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let dir = parent.metadata()?;
        let file = path.symlink_metadata()?;
        // SAFETY: geteuid takes no arguments and cannot fail.
        let owner = unsafe { libc::geteuid() };
        ensure!(
            dir.uid() == owner
                && dir.mode() & 0o077 == 0
                && file.uid() == owner
                && file.mode() & 0o022 == 0,
            "Expected private host profile"
        );
    }
    ensure!(
        bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{'),
        "Expected profile object"
    );
    let profile: Profile = serde_json::from_slice(&bytes)?;
    ensure!(
        profile.approved
            && profile.version == 1
            && profile.worktree.is_absolute()
            && profile.worktree.canonicalize()? == root,
        "Unapproved profile"
    );
    for part in profile.worktree.ancestors() {
        ensure!(!is_link(part)?, "Redirected worktree");
    }
    profile.contract.validate()?;
    ensure!(
        !profile.contract.checks.is_empty() && profile.contract.replacement.is_none(),
        "Expected explicit baseline checks"
    );
    Ok(profile)
}

fn external_program(program: &str, root: &Path, common: &Path) -> Result<String> {
    let requested = Path::new(program);
    ensure!(
        requested.is_absolute() || !program.contains(['/', '\\', ':']),
        "Relative program"
    );
    let program = resolve_binary(program, None).context("Missing executable")?;
    let path = Path::new(&program).canonicalize()?;
    let directory = Path::new(&program)
        .parent()
        .context("Missing executable directory")?
        .canonicalize()?;
    for candidate in [&directory, &path] {
        for tree in [root, common] {
            #[cfg(windows)]
            let inside = Path::new(&candidate.to_string_lossy().to_lowercase())
                .starts_with(tree.to_string_lossy().to_lowercase());
            #[cfg(not(windows))]
            let inside = candidate.starts_with(tree);
            ensure!(!inside, "Checkout executable");
        }
    }
    #[cfg(windows)]
    ensure!(
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe")),
        "Expected executable"
    );
    // Preserve the selected executable name for multi-call tools such as rustup.
    Ok(program)
}

fn environment(cmd: &mut Command) {
    cmd.env_clear().env("CHALDEA_MANAGED_TURN", "1");
    for key in [
        "PATH",
        "HOME",
        "TMPDIR",
        "TEMP",
        "TMP",
        "LANG",
        "LC_ALL",
        "RUSTUP_HOME",
        "CARGO_HOME",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "SystemRoot",
        "ComSpec",
        "PATHEXT",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
        "PLAYWRIGHT_BROWSERS_PATH",
    ] {
        if let Some(value) = env::var_os(key) {
            cmd.env(key, value);
        }
    }
}

fn outcome(dod: &DodResult) -> (&'static str, &'static str) {
    match dod.failure_sig.as_deref() {
        None if dod.passed => ("PASS", "verified"),
        Some("unknown-exit" | "dod-audit-failed" | "missing-evidence" | "required-skip") => {
            ("BLOCKED", "missing-evidence")
        }
        Some("dod-mutated-worktree") => ("FAIL", "worktree-changed"),
        Some("empty-selection") => ("FAIL", "empty-selection"),
        _ if dod
            .results
            .last()
            .is_some_and(|r| r.exit_code < 0 || matches!(r.exit_code, 126 | 127)) =>
        {
            ("BLOCKED", "tool-unavailable")
        }
        _ => ("FAIL", "check-failed"),
    }
}

/// The caller controls host tools, Git configuration and a private profile
/// directory (including its inherited ACLs). No installation or discovery writes.
pub fn verify(root: &Path, profile: Option<&Path>) -> Result<Value> {
    let root = root.canonicalize()?;
    let before = snapshot_worktree(&root)?;
    ensure!(before.git_ok, "Git identity unavailable");
    let revision = &before.rev_id;
    let blocked = |reason: &str| json!({"verdict":"BLOCKED", "revision":revision, "reason":reason, "checks":[]});
    let path = profile
        .map(Path::to_owned)
        .or_else(|| env::home_dir().map(|p| p.join(".config/chaldea/verify.json")))
        .context("Missing profile location")?;
    let repo = resolve_git_common_root(&root)
        .context("Missing Git repository")?
        .canonicalize()?;
    let Ok(mut approved) = load(&path, &root, &repo) else {
        return Ok(blocked("missing-or-invalid-profile"));
    };
    if approved.revision != *revision {
        return Ok(blocked("revision-mismatch"));
    }
    if !before.diff_check_ok {
        return Ok(
            json!({"verdict":"FAIL", "revision":revision, "reason":"diff-check", "checks":[]}),
        );
    }
    for check in &mut approved.contract.checks {
        let Ok(program) = external_program(&check.argv[0], &root, &repo) else {
            return Ok(blocked("unavailable-or-unsafe-program"));
        };
        check.argv[0] = program;
    }
    let contract = &approved.contract;
    let Ok(required) = approved.requirements(&root) else {
        return Ok(blocked("invalid-feature-map"));
    };
    if !contract.protected_paths.is_empty()
        || !contract.forbidden_imports.is_empty()
        || contract.suppression_policy.is_some()
    {
        let inventory = Inventory::collect(&root, contract)?;
        inventory.require_coverage(contract)?;
        if contract.suppression_policy.is_some() && inventory.has_unapproved_suppressions() {
            return Ok(blocked("unapproved-suppression"));
        }
        if Inventory::default().compare(&inventory, contract, revision) == Change::Dependency {
            return Ok(
                json!({"verdict":"FAIL", "revision":revision, "reason":"forbidden-import", "checks":[]}),
            );
        }
    }
    let ready = snapshot_worktree(&root)?;
    if !ready.git_ok
        || !ready.diff_check_ok
        || before.dirty_hash != ready.dirty_hash
        || before.file_stats != ready.file_stats
        || before.changed_paths != ready.changed_paths
    {
        return Ok(blocked("unstable-worktree"));
    }
    let host = path.parent().context("Missing profile directory")?;
    let mut runs = Vec::with_capacity(contract.checks.len());
    let (dod, _) = run_guarded_dod(
        &root,
        contract,
        Duration::from_secs(120),
        Some(revision),
        || Ok(crate::resources::Permit::default()),
        |cmd, _| {
            let i = runs.len();
            environment(cmd);
            runs.push(Run::begin(
                cmd,
                host,
                revision,
                &contract.checks[i].id,
                !required[i].is_empty(),
            )?);
            Ok(cmd.spawn())
        },
    )?;
    let finished = SystemTime::now();
    let (mut verdict, mut reason) = outcome(&dod);
    let mut rows = Vec::with_capacity(runs.len());
    for (i, run) in runs.iter().enumerate() {
        let end = runs.get(i + 1).map_or(finished, |next| next.started);
        let check = &contract.checks[i];
        let result = dod.results.get(i);
        let counts = result.and_then(|r| r.counts.as_ref());
        let mut artifacts = Vec::new();
        if result.is_some_and(|r| r.exit_code == 0) && !required[i].is_empty() {
            match run.collect(required[i], end) {
                Ok((refs, passed)) => {
                    artifacts = refs;
                    if !passed {
                        (verdict, reason) = ("FAIL", "scenario-failed");
                    }
                }
                Err(_) => {
                    if verdict == "PASS" {
                        (verdict, reason) = ("BLOCKED", "invalid-artifacts");
                    }
                }
            }
        }
        rows.push(
            json!({"id":check.id, "kind":check.kind, "invocation":run.invocation,
            "started_at":chrono::DateTime::<chrono::Utc>::from(run.started).to_rfc3339(),
            "finished_at":chrono::DateTime::<chrono::Utc>::from(end).to_rfc3339(),
            "exit_code":result.map(|r| r.exit_code), "executed":counts.map(|c| c.executed),
            "ignored":counts.map(|c| c.ignored), "artifacts":artifacts}),
        );
    }
    Ok(json!({"verdict":verdict, "revision":revision, "reason":reason, "checks":rows}))
}
