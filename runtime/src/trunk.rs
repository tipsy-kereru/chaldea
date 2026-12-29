//! Read-only checks for short-lived branches. Nothing here fetches, merges, rebases or
//! deletes: the coordinator owns those steps, and no verdict grants authority for them.
use crate::disk_gate::{git_at, matches_allowed, valid_allowed_path};
use crate::store::{is_link, resolve, validate_state_dir};
use anyhow::{bail, ensure, Context, Result};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    io::{Seek, Write},
    path::{Component, Path, PathBuf},
    process::Stdio,
};

const AUTHORITY: &str = "none: this tool grants no merge or deletion authority";
const PASS: u8 = 0;
const FAIL: u8 = 1;
const BLOCKED: u8 = 2;
const CONDITIONAL: u8 = 3;

#[derive(Debug, clap::Subcommand)]
pub enum Trunk {
    /// Report branch age, drift, dirty files and placement for every worktree
    Hygiene {
        #[arg(long)]
        repo: PathBuf,
        /// Coordinator-owned node file outside every checkout
        #[arg(long)]
        nodes: PathBuf,
        /// Also measure each worktree on disk (slow)
        #[arg(long)]
        sizes: bool,
        #[arg(long)]
        json: bool,
    },
    /// Find nodes whose paths may collide and must run one after another
    Overlap {
        #[arg(long)]
        nodes: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Decide whether a reviewed head still matches the current trunk
    Check {
        #[arg(long)]
        repo: PathBuf,
        #[arg(long)]
        nodes: PathBuf,
        #[arg(long)]
        node: String,
        /// Full SHA of the base used at review
        #[arg(long)]
        base: String,
        /// Full SHA of the head that received the final PASS
        #[arg(long)]
        reviewed: String,
        /// Full SHA after rebasing; omit to predict before a rebase
        #[arg(long)]
        candidate: Option<String>,
        /// Tree ID recorded when uncommitted content passed review; the reviewed commit must
        /// contain exactly that content
        #[arg(long)]
        pass_tree: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Inspect a merged worktree before removal; never removes it
    Cleanup {
        #[arg(long)]
        repo: PathBuf,
        #[arg(long)]
        worktree: PathBuf,
        /// Full SHA that was reviewed and integrated
        #[arg(long)]
        head: String,
        /// Integration branch; defaults to the branch of the main checkout
        #[arg(long)]
        trunk: Option<String>,
        /// Build output outside the worktree
        #[arg(long)]
        target_dir: Vec<PathBuf>,
        #[arg(long)]
        json: bool,
    },
}

impl Trunk {
    /// Print one verdict and return its exit code.
    pub fn run(&self) -> u8 {
        let (name, as_json, result) = match self {
            Self::Hygiene {
                repo,
                nodes,
                sizes,
                json,
            } => ("hygiene", *json, hygiene(repo, nodes, *sizes)),
            Self::Overlap { nodes, json } => ("overlap", *json, overlap(nodes)),
            Self::Check {
                repo,
                nodes,
                node,
                base,
                reviewed,
                candidate,
                pass_tree,
                json,
            } => (
                "check",
                *json,
                check(
                    repo,
                    nodes,
                    node,
                    [base, reviewed],
                    candidate.as_deref(),
                    pass_tree.as_deref(),
                ),
            ),
            Self::Cleanup {
                repo,
                worktree,
                head,
                trunk,
                target_dir,
                json,
            } => (
                "cleanup",
                *json,
                cleanup(repo, worktree, head, trunk.as_deref(), target_dir),
            ),
        };
        let (code, mut report) = result.unwrap_or_else(|error| {
            let mut report = json!({"reasons": [format!("{error:#}")]});
            if name == "check" {
                report["case"] = "BLOCKED".into();
            }
            (BLOCKED, report)
        });
        let status = ["PASS", "FAIL", "BLOCKED", "CONDITIONAL"][usize::from(code)];
        report["command"] = name.into();
        report["status"] = status.into();
        report["exit_code"] = code.into();
        report["authority"] = AUTHORITY.into();
        if as_json {
            println!("{report}");
        } else {
            let case = report["case"].as_str().map(|c| format!(" case={c}"));
            let trunk = report["trunk_branch"]
                .as_str()
                .map(|t| format!(" trunk_branch={t}"));
            let unlisted = report["unlisted_local_branches"]
                .as_array()
                .map(|b| format!(" unlisted_local_branches={}", b.len()));
            let line = format!(
                "trunk {name}: {status}{}{}{} reasons={}; authority {AUTHORITY}",
                case.unwrap_or_default(),
                trunk.unwrap_or_default(),
                unlisted.unwrap_or_default(),
                report["reasons"]
            );
            println!("{}", line.replace(char::is_control, " "));
        }
        code
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeFile {
    version: u8,
    trunk: String,
    /// Project additions to the built-in shared paths.
    #[serde(default)]
    shared_paths: Vec<String>,
    nodes: Vec<Node>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Node {
    id: String,
    branch: String,
    allowed_paths: Vec<String>,
    #[serde(default)]
    contract_paths: Vec<String>,
    #[serde(default)]
    carry_review: bool,
    /// Undeclared is not the same as unnecessary.
    security_review: Option<bool>,
    expires: String,
}

impl Node {
    fn expired(&self) -> Result<bool> {
        let expires = DateTime::parse_from_rfc3339(&self.expires)
            .with_context(|| format!("invalid expires for node {}", self.id))?;
        Ok(expires < Utc::now())
    }
}

fn full_ref(name: &str) -> Result<String> {
    ensure!(
        !name.is_empty()
            && !name.starts_with('-')
            && !name.contains("..")
            && !name.contains("@{")
            && !name.contains([' ', '~', '^', ':', '?', '*', '[', '\\'])
            && !name.contains(char::is_control),
        "invalid branch name"
    );
    Ok(
        if name.starts_with("refs/heads/") || name.starts_with("refs/remotes/") {
            name.to_owned()
        } else {
            format!("refs/heads/{name}")
        },
    )
}

/// Branch name without its namespace, so `main` and `origin/main` compare equal.
fn short(name: &str) -> &str {
    name.strip_prefix("refs/remotes/")
        .and_then(|rest| rest.split_once('/'))
        .map(|(_, branch)| branch)
        .or_else(|| name.strip_prefix("refs/heads/"))
        .unwrap_or(name)
}

/// Canonical form for comparisons; Windows paths differ only by case.
fn key(path: &Path) -> Result<PathBuf> {
    let path = resolve(path)?;
    #[cfg(windows)]
    let path = PathBuf::from(path.to_str().context("non-UTF8 path")?.to_lowercase());
    Ok(path)
}

/// An absolute path with no traversal, symlink or junction in any component.
fn direct(path: &Path) -> Result<PathBuf> {
    ensure!(path.is_absolute(), "expected an absolute path");
    ensure!(
        !path.components().any(|c| c == Component::ParentDir),
        "path traversal is not allowed"
    );
    validate_state_dir(path, &[])
}

fn load_nodes(path: &Path, repo: Option<&Repo>) -> Result<NodeFile> {
    let path = direct(path).context("invalid --nodes path")?;
    let own = key(&path)?;
    for ancestor in path.ancestors().skip(1) {
        ensure!(
            !ancestor.join(".git").try_exists()?,
            "--nodes must be outside every checkout"
        );
    }
    if let Some(repo) = repo {
        ensure!(
            !own.starts_with(&repo.common),
            "--nodes must be outside every checkout"
        );
        for tree in &repo.trees {
            ensure!(
                !own.starts_with(key(&tree.path)?),
                "--nodes must be outside every checkout"
            );
        }
    }
    let bytes = chaldea_settings::handoff::read_receipt(&path)?.context("missing --nodes file")?;
    let file: NodeFile = serde_json::from_slice(&bytes).context("invalid --nodes file")?;
    ensure!(file.version == 1, "unsupported --nodes version");
    let trunk = full_ref(&file.trunk)?;
    ensure!(
        file.shared_paths.iter().all(|p| valid_allowed_path(p)),
        "invalid shared_paths"
    );
    ensure!(!file.nodes.is_empty(), "expected at least one node");
    let mut ids = BTreeSet::new();
    let mut branches = BTreeSet::new();
    for node in &file.nodes {
        ensure!(
            !node.id.trim().is_empty() && ids.insert(&node.id),
            "node IDs must be unique and nonempty"
        );
        let branch = full_ref(&node.branch)?;
        ensure!(
            branch.starts_with("refs/heads/")
                && short(&branch) != short(&trunk)
                && branches.insert(branch),
            "node branches must be unique local branches other than trunk"
        );
        ensure!(
            !node.allowed_paths.is_empty()
                && node
                    .allowed_paths
                    .iter()
                    .chain(&node.contract_paths)
                    .all(|p| valid_allowed_path(p)),
            "invalid paths for node {}",
            node.id
        );
        node.expired()?;
    }
    Ok(file)
}

fn git(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    match git_code(root, args)? {
        (Some(0), stdout) => Ok(stdout),
        _ => bail!("git {} failed", args.first().unwrap_or(&"")),
    }
}

fn git_code(root: &Path, args: &[&str]) -> Result<(Option<i32>, Vec<u8>)> {
    // Local rewrites must not change history.
    let output = git_at(root, args)
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_GRAFT_FILE", "/dev/null")
        .stdin(Stdio::null())
        .output()
        .context("cannot run git")?;
    Ok((output.status.code(), output.stdout))
}

fn full_id(id: &str) -> Result<String> {
    ensure!(
        matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit()),
        "expected a full object ID"
    );
    Ok(id.to_ascii_lowercase())
}

fn text(bytes: Vec<u8>) -> Result<String> {
    Ok(String::from_utf8(bytes)
        .context("non-UTF8 git output")?
        .trim()
        .to_owned())
}

struct Tree {
    path: PathBuf,
    head: String,
    branch: Option<String>,
    bare: bool,
    locked: bool,
}

struct Repo {
    root: PathBuf,
    common: PathBuf,
    /// Git lists the main worktree first.
    trees: Vec<Tree>,
}

fn common_dir(root: &Path) -> Result<PathBuf> {
    let raw = text(git(
        root,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?)?;
    key(Path::new(&raw))
}

impl Repo {
    fn open(path: &Path) -> Result<Self> {
        let root = direct(path).context("invalid --repo path")?;
        ensure!(
            text(git(&root, &["rev-parse", "--show-prefix"])?)?.is_empty(),
            "--repo must be a checkout root"
        );
        let common = common_dir(&root)?;
        let raw = git(&root, &["worktree", "list", "--porcelain", "-z"])?;
        let mut trees: Vec<Tree> = Vec::new();
        for line in std::str::from_utf8(&raw)
            .context("non-UTF8 worktree list")?
            .split('\0')
        {
            let (name, value) = line.split_once(' ').unwrap_or((line, ""));
            if name == "worktree" {
                trees.push(Tree {
                    path: value.into(),
                    head: String::new(),
                    branch: None,
                    bare: false,
                    locked: false,
                });
            } else if let Some(tree) = trees.last_mut() {
                match name {
                    "HEAD" => tree.head = value.into(),
                    "branch" => tree.branch = Some(value.into()),
                    "bare" => tree.bare = true,
                    "locked" => tree.locked = true,
                    _ => {}
                }
            }
        }
        ensure!(!trees.is_empty(), "no registered worktree");
        Ok(Self {
            root,
            common,
            trees,
        })
    }

    fn find_ref(&self, name: &str) -> Result<Option<String>> {
        let object = format!("{name}^{{commit}}");
        let args = [
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &object,
        ];
        match git_code(&self.root, &args)? {
            (Some(0), sha) => Ok(Some(text(sha)?)),
            (Some(1), _) => Ok(None),
            _ => bail!("git rev-parse failed"),
        }
    }

    fn trunk(&self, name: &str) -> Result<String> {
        self.find_ref(&full_ref(name)?)?
            .context("trunk branch not found")
    }

    /// Accept only the full ID of an existing commit, never a name or an abbreviation.
    fn commit(&self, sha: &str) -> Result<String> {
        let sha = full_id(sha)?;
        ensure!(
            self.find_ref(&sha)?.as_ref() == Some(&sha),
            "commit not found: {sha}"
        );
        Ok(sha)
    }

    fn tree_of(&self, commit: &str) -> Result<String> {
        let object = format!("{commit}^{{tree}}");
        text(git(
            &self.root,
            &["rev-parse", "--verify", "--end-of-options", &object],
        )?)
    }

    fn is_ancestor(&self, old: &str, new: &str) -> Result<bool> {
        match git_code(&self.root, &["merge-base", "--is-ancestor", "--", old, new])?.0 {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => bail!("git merge-base failed"),
        }
    }

    fn owns(&self, tree: &Path) -> bool {
        // A replaced folder can keep the registered path but belong to another repository.
        common_dir(tree).is_ok_and(|common| common == self.common)
            && git(tree, &["rev-parse", "--show-prefix"])
                .is_ok_and(|p| p.iter().all(u8::is_ascii_whitespace))
    }

    fn delta(&self, old: &str, new: &str) -> Result<Delta> {
        let raw = git(
            &self.root,
            &[
                "diff",
                "--raw",
                "--no-renames",
                "--no-abbrev",
                "--ignore-submodules=none",
                "--no-relative",
                "-z",
                "--end-of-options",
                old,
                new,
                "--",
            ],
        )?;
        let mut files = Vec::new();
        let mut fields = std::str::from_utf8(&raw)
            .context("non-UTF8 path in diff")?
            .split('\0');
        while let Some(meta) = fields.next().filter(|s| !s.is_empty()) {
            let path = fields.next().context("invalid raw diff")?;
            let gitlink = meta
                .split(' ')
                .take(2)
                .any(|mode| mode.trim_start_matches(':') == "160000");
            files.push((path.to_owned(), gitlink));
        }
        Ok(Delta { raw, files })
    }

    /// Reference output only; `None` when Git cannot compute it.
    fn patch_id(&self, old: &str, new: &str) -> Option<String> {
        let args = [
            "diff",
            "--color=never",
            "--no-renames",
            "--end-of-options",
            old,
            new,
            "--",
        ];
        let patch = git(&self.root, &args).ok()?;
        let mut file = tempfile::tempfile().ok()?;
        file.write_all(&patch).ok()?;
        file.rewind().ok()?;
        let output = git_at(&self.root, &["patch-id", "--verbatim"])
            .stdin(file)
            .output()
            .ok()?;
        let id = String::from_utf8(output.stdout).ok()?;
        if !output.status.success() {
            return None;
        }
        first_id(&id, patch.is_empty())
    }
}

/// No ID for a nonempty patch means Git did not understand it, not that it is empty.
fn first_id(output: &str, empty_patch: bool) -> Option<String> {
    match output.split_whitespace().next() {
        Some(id) => Some(id.to_owned()),
        None => empty_patch.then(String::new),
    }
}

struct Delta {
    raw: Vec<u8>,
    files: Vec<(String, bool)>,
}

impl Delta {
    fn select(&self, keep: impl Fn(&str, bool) -> bool) -> Vec<&str> {
        self.files
            .iter()
            .filter(|(path, gitlink)| keep(path, *gitlink))
            .map(|(path, _)| path.as_str())
            .collect()
    }
}

struct Status {
    dirty: Vec<String>,
    ignored: Vec<String>,
}

fn status(tree: &Path) -> Result<Status> {
    let raw = git(
        tree,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "-uall",
            "--ignored=matching",
            "--ignore-submodules=none",
            "--no-renames",
        ],
    )?;
    let mut status = Status {
        dirty: Vec::new(),
        ignored: Vec::new(),
    };
    for entry in std::str::from_utf8(&raw)
        .context("non-UTF8 path in status")?
        .split('\0')
        .filter(|s| !s.is_empty())
    {
        let path = entry.get(3..).context("invalid git status")?.to_owned();
        if entry.starts_with("!!") {
            status.ignored.push(path);
        } else {
            status.dirty.push(path);
        }
    }
    Ok(status)
}

/// Pattern components, lowercased because the same repository may be checked out on a
/// case-insensitive filesystem.
fn segments(pattern: &str) -> Vec<String> {
    pattern
        .replace('\\', "/")
        .to_lowercase()
        .split('/')
        .filter(|part| !matches!(*part, "" | "."))
        .map(str::to_owned)
        .collect()
}

/// Literal components before the first wildcard.
fn fixed_prefix(pattern: &str) -> Vec<String> {
    let mut parts = segments(pattern);
    let fixed = parts.iter().take_while(|p| !p.contains(['*', '?', '[']));
    parts.truncate(fixed.count());
    parts
}

fn may_overlap(a: &str, b: &str) -> bool {
    fixed_prefix(a)
        .iter()
        .zip(&fixed_prefix(b))
        .all(|(x, y)| x == y)
}

/// Whether a changed file falls under a pattern or sits where the pattern needs a folder.
fn touches(path: &str, pattern: &str) -> bool {
    let path = path.to_lowercase();
    matches_allowed(&path, &pattern.to_lowercase()) || blocks_folder(&path, &segments(pattern))
}

/// Whether the whole path matches the leading components of a pattern. `**` may stand for any
/// number of folders, so every path that reaches it counts.
fn blocks_folder(path: &str, pattern: &[String]) -> bool {
    let mut pattern = pattern.iter();
    for part in path.split('/') {
        match pattern.next().map(String::as_str) {
            Some("**") => return true,
            Some(segment) if glob::Pattern::new(segment).is_ok_and(|p| !p.matches(part)) => {
                return false
            }
            Some(_) => {}
            None => return false,
        }
    }
    true
}

// Manifests, lockfiles, toolchains, CI and agent instructions can affect every node.
const SHARED_FILES: &[&str] = &[
    ".chaldea-settings.json",
    ".clippy.toml",
    ".cursorrules",
    ".drone.yml",
    ".editorconfig",
    ".gitattributes",
    ".gitignore",
    ".gitlab-ci.yml",
    ".gitmodules",
    ".node-version",
    ".npmrc",
    ".nvmrc",
    ".pre-commit-config.yaml",
    ".python-version",
    ".ruby-version",
    ".rustfmt.toml",
    ".tool-versions",
    ".travis.yml",
    ".windsurfrules",
    ".yarnrc.yml",
    "agents.md",
    "appveyor.yml",
    "azure-pipelines.yml",
    "bitbucket-pipelines.yml",
    "build.gradle",
    "build.gradle.kts",
    "bun.lockb",
    "cargo.toml",
    "claude.md",
    "clippy.toml",
    "cmakelists.txt",
    "codeowners",
    "composer.json",
    "copilot-instructions.md",
    "deno.json",
    "deno.jsonc",
    "directory.build.props",
    "directory.packages.props",
    "flake.nix",
    "gemfile",
    "gemini.md",
    "global.json",
    "go.mod",
    "go.sum",
    "go.work",
    "go.work.sum",
    "gradle.lockfile",
    "gradle.properties",
    "jenkinsfile",
    "lake-manifest.json",
    "lakefile.lean",
    "lakefile.toml",
    "lean-toolchain",
    "lerna.json",
    "libs.versions.toml",
    "makefile",
    "mise.toml",
    "mix.exs",
    "npm-shrinkwrap.json",
    "nx.json",
    "package-lock.json",
    "package.json",
    "package.resolved",
    "package.swift",
    "packages.lock.json",
    "pipfile",
    "pnpm-lock.yaml",
    "pnpm-workspace.yaml",
    "pom.xml",
    "pubspec.yaml",
    "pyproject.toml",
    "review.md",
    "rust-toolchain",
    "rust-toolchain.toml",
    "rustfmt.toml",
    "settings.gradle",
    "settings.gradle.kts",
    "setup.cfg",
    "setup.py",
    "skill.md",
    "turbo.json",
];
const SHARED_FOLDERS: &[&str] = &[
    ".agents",
    ".buildkite",
    ".cargo",
    ".chaldea",
    ".circleci",
    ".claude",
    ".codex",
    ".cursor",
    ".gemini",
    ".github",
    ".gitlab",
    ".omp",
    ".opencode",
    "skills",
];

fn shared(path: &str) -> bool {
    let path = path.to_lowercase();
    let (folders, name) = path.rsplit_once('/').unwrap_or(("", &path));
    // Names that other platforms would read as a different path cannot be compared safely.
    path.contains(['\\', ':'])
        || path.contains(char::is_control)
        || SHARED_FILES.contains(&name)
        || [".lock", ".sln", ".csproj"]
            .iter()
            .any(|ext| name.ends_with(ext))
        || (name.starts_with("tsconfig") && name.ends_with(".json"))
        || (name.starts_with("requirements") && name.ends_with(".txt"))
        || folders.split('/').any(|f| SHARED_FOLDERS.contains(&f))
}

fn overlap(nodes: &Path) -> Result<(u8, Value)> {
    let file = load_nodes(nodes, None)?;
    let mut found = Vec::new();
    for (i, a) in file.nodes.iter().enumerate() {
        for b in &file.nodes[i + 1..] {
            for (kind, left, right) in [
                ("allowed/allowed", &a.allowed_paths, &b.allowed_paths),
                ("allowed/contract", &a.allowed_paths, &b.contract_paths),
                ("contract/allowed", &a.contract_paths, &b.allowed_paths),
            ] {
                for x in left {
                    for y in right.iter().filter(|y| may_overlap(x, y)) {
                        found.push(json!({"nodes": [a.id, b.id], "kind": kind, "paths": [x, y]}));
                    }
                }
            }
        }
    }
    let clear = found.is_empty();
    Ok((
        if clear { PASS } else { FAIL },
        json!({
            "overlap": found,
            "reasons": if clear { vec![] } else { vec!["paths_may_overlap"] },
            "next": if clear { "parallel_allowed" } else { "run_serially_or_narrow_paths" },
        }),
    ))
}

fn check(
    repo: &Path,
    nodes: &Path,
    id: &str,
    [base, reviewed]: [&str; 2],
    candidate: Option<&str>,
    pass_tree: Option<&str>,
) -> Result<(u8, Value)> {
    let repo = Repo::open(repo)?;
    let file = load_nodes(nodes, Some(&repo))?;
    let node = file
        .nodes
        .iter()
        .find(|n| n.id == id)
        .context("node not found in --nodes")?;
    let base = repo.commit(base).context("invalid --base")?;
    let reviewed = repo.commit(reviewed).context("invalid --reviewed")?;
    let candidate = candidate
        .map(|sha| repo.commit(sha))
        .transpose()
        .context("invalid --candidate")?;
    if let Some(tree) = pass_tree {
        ensure!(
            repo.tree_of(&reviewed)? == full_id(tree).context("invalid --pass-tree")?,
            "pass_tree_mismatch: the reviewed commit differs from the content that passed review"
        );
    }
    let trunk = repo.trunk(&file.trunk)?;

    let branch = full_ref(&node.branch)?;
    let tip = repo.find_ref(&branch)?.context("node branch not found")?;
    ensure!(
        &tip == candidate.as_ref().unwrap_or(&reviewed),
        "node branch does not point to the supplied revision"
    );
    let node_tree = repo
        .trees
        .iter()
        .find(|t| t.branch.as_deref() == Some(&branch))
        .map(|t| t.path.as_path());
    for tree in std::iter::once(repo.root.as_path()).chain(node_tree) {
        ensure!(repo.owns(tree), "worktree does not match its registration");
        ensure!(status(tree)?.dirty.is_empty(), "worktree is dirty");
    }
    ensure!(
        repo.is_ancestor(&base, &reviewed)?,
        "base is not an ancestor of the reviewed head"
    );
    ensure!(
        repo.is_ancestor(&base, &trunk)?,
        "base is not an ancestor of trunk"
    );

    let reviewed_delta = repo.delta(&base, &reviewed)?;
    let trunk_delta = repo.delta(&base, &trunk)?;
    let outside = reviewed_delta
        .select(|path, _| !node.allowed_paths.iter().any(|p| matches_allowed(path, p)));
    let overlap = trunk_delta.select(|path, _| {
        node.allowed_paths
            .iter()
            .chain(&node.contract_paths)
            .any(|p| touches(path, p))
    });
    let is_shared = |path: &str, gitlink: bool| {
        gitlink || shared(path) || file.shared_paths.iter().any(|p| touches(path, p))
    };
    let shared: BTreeSet<_> = reviewed_delta
        .select(is_shared)
        .into_iter()
        .chain(trunk_delta.select(is_shared))
        .collect();

    // Always compare with the originally reviewed pair, so repeated rebases cannot drift.
    let mut delta_equal = None;
    let mut patch_equal = None;
    let mut reasons = Vec::new();
    if let Some(head) = &candidate {
        if !repo.is_ancestor(&trunk, head)? {
            reasons.push("candidate_not_on_trunk");
        }
        let range = format!("{trunk}..{head}");
        let merges = text(git(
            &repo.root,
            &["rev-list", "--count", "--min-parents=2", &range, "--"],
        )?)?;
        if merges != "0" {
            reasons.push("candidate_contains_merge");
        }
        let equal = repo.delta(&trunk, head)?.raw == reviewed_delta.raw;
        if !equal {
            reasons.push("delta_changed");
        }
        delta_equal = Some(equal);
        patch_equal = repo
            .patch_id(&base, &reviewed)
            .zip(repo.patch_id(&trunk, head))
            .map(|(a, b)| a == b);
    }
    for (failed, reason) in [
        (!outside.is_empty(), "outside_allowed_paths"),
        (!overlap.is_empty(), "trunk_overlaps_node"),
        (!shared.is_empty(), "shared_path_changed"),
        (!node.carry_review, "carry_review_not_enabled"),
        (
            node.security_review != Some(false),
            "security_review_required_or_undeclared",
        ),
    ] {
        if failed {
            reasons.push(reason);
        }
    }

    let same_head = candidate.as_ref().is_none_or(|h| *h == reviewed);
    let unchanged = trunk == base && same_head;
    let prediction = candidate.is_none() && !unchanged;
    if trunk == base && !same_head {
        // Not a rebase: the content or history under review was replaced.
        reasons.push("candidate_differs_from_reviewed");
    }
    let predicted = prediction && reasons.is_empty();
    if prediction {
        reasons.push("candidate_required");
    }
    // Only a supplied candidate has had every Case B condition checked.
    let eligible = !unchanged && reasons.is_empty();
    let (code, case, next) = if unchanged {
        // The PASS still stands, but it covers a change this node was not allowed to make.
        reasons.retain(|r| *r == "outside_allowed_paths");
        if reasons.is_empty() {
            (PASS, "A", "apply_remaining_gates_to_reviewed_head")
        } else {
            (FAIL, "A", "reconcile_allowed_paths_before_promotion")
        }
    } else if eligible {
        // The review carries over, the checks do not: `carry_needs_checks` in Run.lean.
        (CONDITIONAL, "B", "rerun_required_dod")
    } else {
        (FAIL, "C", "reverify_and_rereview_same_round")
    };
    Ok((
        code,
        json!({
            "case": case,
            "node": node.id,
            "base": base,
            "reviewed": reviewed,
            "trunk": trunk,
            "candidate": candidate,
            "prediction": prediction,
            "rebase_predicted_eligible": predicted,
            "case_b_eligible": eligible,
            "outside_allowed": outside,
            "overlap": overlap,
            "shared": shared,
            "pass_tree_equal": pass_tree.map(|_| true),
            "delta_equal": delta_equal,
            "patch_id_verbatim_equal": patch_equal,
            "reasons": reasons,
            "next": next,
        }),
    ))
}

fn in_worktrees_folder(path: &Path) -> bool {
    path.parent()
        .and_then(Path::file_name)
        .is_some_and(|name| name.eq_ignore_ascii_case("worktrees"))
}

fn contains_either(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// Bytes on disk without following links; `None` if any entry cannot be read.
fn size(root: &Path) -> Option<u64> {
    let mut total = 0;
    let mut pending = vec![root.to_owned()];
    while let Some(path) = pending.pop() {
        if is_link(&path).ok()? {
            continue;
        }
        let meta = fs::symlink_metadata(&path).ok()?;
        if meta.is_dir() {
            for entry in fs::read_dir(&path).ok()? {
                pending.push(entry.ok()?.path());
            }
        } else {
            total += meta.len();
        }
    }
    Some(total)
}

fn hygiene(repo: &Path, nodes: &Path, sizes: bool) -> Result<(u8, Value)> {
    let repo = Repo::open(repo)?;
    let file = load_nodes(nodes, Some(&repo))?;
    let trunk_ref = full_ref(&file.trunk)?;
    let trunk = repo.trunk(&file.trunk)?;
    let mut branches = Vec::new();
    for node in &file.nodes {
        branches.push((full_ref(&node.branch)?, node));
    }
    let listed = |name: &str| branches.iter().find(|(b, _)| b == name).map(|(_, n)| *n);

    let mut violations = Vec::new();
    let mut flag = |rule: &str, subject: &str| {
        violations.push(json!({"rule": rule, "subject": subject}));
    };
    let refs = |extra: &[&str]| {
        let mut args = vec!["for-each-ref", "--format=%(refname)"];
        args.extend(extra);
        args.push("refs/heads/");
        text(git(&repo.root, &args)?)
    };
    let merged = refs(&[&format!("--merged={trunk}")])?;
    let mut unlisted = Vec::new();
    for name in refs(&[])?.lines() {
        let attached = repo.trees.iter().any(|t| t.branch.as_deref() == Some(name));
        match listed(name) {
            Some(node) if node.expired()? => flag("expired", name),
            None if short(name) != short(&trunk_ref) => {
                if attached {
                    flag("unlisted_worktree_branch", name);
                } else {
                    // May belong to the user, so report it without failing.
                    unlisted.push(json!({"branch": name,
                        "merged": merged.lines().any(|m| m == name)}));
                }
            }
            _ => {}
        }
    }

    let mut keys = Vec::new();
    for tree in &repo.trees {
        keys.push(key(&tree.path)?);
    }
    let mut folders = BTreeSet::new();
    let mut rows = Vec::new();
    for (index, tree) in repo.trees.iter().enumerate() {
        let main = index == 0;
        if tree.bare {
            continue;
        }
        let label = tree.path.to_string_lossy();
        let node = tree.branch.as_deref().and_then(listed);
        if tree.branch.is_none() {
            flag("detached_head", &label);
        }
        if !main {
            let own = &keys[index];
            let nested = contains_either(own, &repo.common)
                || keys
                    .iter()
                    .enumerate()
                    .any(|(other, k)| other != index && contains_either(own, k));
            let placed = in_worktrees_folder(&tree.path);
            if nested || !placed {
                flag("outside_worktrees_folder", &label);
            }
            if let Some(parent) = tree.path.parent().filter(|_| placed) {
                folders.insert(parent.to_owned());
            }
        }
        if !tree.path.is_dir() || is_link(&tree.path)? || !repo.owns(&tree.path) {
            flag("folder_registration_mismatch", &label);
            rows.push(json!({"path": label, "branch": tree.branch, "main": main,
                "head": tree.head, "available": false}));
            continue;
        }
        let dirty = status(&tree.path)?.dirty.len();
        if main && dirty > 0 {
            flag("main_checkout_dirty", &label);
        }
        let range = format!("{trunk}...{}", tree.head);
        let counts = text(git(
            &repo.root,
            &["rev-list", "--left-right", "--count", &range, "--"],
        )?)?;
        let (behind, unique) = counts.split_once('\t').context("invalid commit count")?;
        let (behind, unique): (u64, u64) = (behind.parse()?, unique.parse()?);
        let stamp = text(git(
            &repo.root,
            &["rev-list", "-1", "--timestamp", &tree.head, "--"],
        )?)?;
        let seconds = stamp.split(' ').next().unwrap_or("").parse()?;
        let last = DateTime::from_timestamp(seconds, 0).context("invalid commit time")?;
        rows.push(json!({
            "path": label,
            "branch": tree.branch,
            "main": main,
            "head": tree.head,
            "available": true,
            "unique_commits": unique,
            "behind": behind,
            "last_commit": last.to_rfc3339(),
            "dirty": dirty,
            // Zero unique commits cannot tell merged work from work not yet committed.
            "state": if main { "main" } else if unique == 0 { "merged_or_unstarted" } else { "active" },
            "expires": node.map(|n| &n.expires),
            "size_bytes": if sizes { size(&tree.path) } else { None },
        }));
    }
    for folder in folders.iter().filter(|f| f.is_dir()) {
        for entry in fs::read_dir(folder)? {
            let path = entry?.path();
            // A link resolves to its target, which may be registered.
            if is_link(&path)? || !keys.contains(&key(&path)?) {
                flag("unregistered_entry", &path.to_string_lossy());
            }
        }
    }
    let reasons: BTreeSet<_> = violations
        .iter()
        .filter_map(|v| v["rule"].as_str())
        .collect();
    Ok((
        if violations.is_empty() { PASS } else { FAIL },
        json!({"trunk_branch": trunk_ref, "trunk": trunk, "worktrees": rows,
            "unlisted_local_branches": unlisted, "reasons": reasons, "violations": violations}),
    ))
}

fn cleanup(
    repo: &Path,
    worktree: &Path,
    head: &str,
    trunk: Option<&str>,
    target_dirs: &[PathBuf],
) -> Result<(u8, Value)> {
    let repo = Repo::open(repo)?;
    let worktree = direct(worktree).context("invalid --worktree path")?;
    let own = key(&worktree)?;
    let mut others = vec![repo.common.clone()];
    let mut target = None;
    for (index, tree) in repo.trees.iter().enumerate() {
        let path = key(&tree.path)?;
        if index > 0 && path == own {
            target = Some(tree);
        } else {
            others.push(path);
        }
    }
    let tree = target.context("--worktree is not a registered linked worktree")?;
    ensure!(
        repo.owns(&worktree),
        "worktree does not match its registration"
    );
    let head = repo.commit(head).context("invalid --head")?;
    ensure!(tree.head == head, "worktree HEAD differs from --head");
    let status = status(&worktree)?;
    ensure!(status.dirty.is_empty(), "worktree is dirty");

    // Without an explicit trunk, assume the main checkout receives integrations.
    let trunk_ref = match trunk {
        Some(name) => full_ref(name).context("invalid --trunk")?,
        None => repo.trees[0]
            .branch
            .clone()
            .context("main checkout is not on a branch; pass --trunk")?,
    };
    ensure!(
        tree.branch.as_deref().map(short) != Some(short(&trunk_ref)),
        "trunk is the branch under cleanup"
    );
    let args = ["symbolic-ref", "--quiet", "refs/remotes/origin/HEAD"];
    let remote = match git_code(&repo.root, &args)? {
        (Some(0), name) => Some(text(name)?),
        (Some(1), _) => None,
        _ => bail!("git symbolic-ref failed"),
    };
    let differs = remote
        .as_ref()
        .is_some_and(|r| short(r) != short(&trunk_ref));
    ensure!(
        trunk.is_some() || !differs,
        "main checkout is not on the remote default branch; pass --trunk"
    );
    let unconfirmed = trunk.is_none() && remote.is_none();
    let trunk = repo.trunk(&trunk_ref)?;

    let mut reasons = Vec::new();
    if !repo.is_ancestor(&head, &trunk)? {
        reasons.push("head_not_in_trunk");
    }
    if !in_worktrees_folder(&worktree) || others.iter().any(|o| contains_either(&own, o)) {
        reasons.push("outside_worktrees_folder");
    }
    if tree.locked {
        reasons.push("worktree_locked");
    }
    let mut outputs = Vec::new();
    for path in target_dirs {
        let dir = direct(path).context("invalid --target-dir path")?;
        let dir_key = key(&dir)?;
        let unsafe_path =
            own.starts_with(&dir_key) || others.iter().any(|o| contains_either(&dir_key, o));
        if unsafe_path && !reasons.contains(&"unsafe_target_dir") {
            reasons.push("unsafe_target_dir");
        }
        outputs.push(json!({"path": dir, "exists": dir.try_exists()?,
            "inside_worktree": dir_key.starts_with(&own), "unsafe": unsafe_path}));
    }
    // Git status hides edits behind these index flags.
    let hidden: Vec<String> = std::str::from_utf8(&git(&worktree, &["ls-files", "-v", "-z"])?)
        .context("non-UTF8 path in index")?
        .split('\0')
        .filter(|s| s.starts_with(|c: char| c == 'S' || c.is_ascii_lowercase()))
        .filter_map(|s| s.get(2..).map(str::to_owned))
        .collect();
    let (build, preserve): (Vec<_>, Vec<_>) = status.ignored.iter().partition(|path| {
        path.split('/')
            .any(|p| matches!(p, "target" | "node_modules" | "__pycache__" | ".lake"))
    });

    let mut manual = vec![
        "confirm_review_pass_and_user_approval",
        "confirm_trunk_and_remote_or_pr_record",
        "confirm_sessions_and_dependents_closed",
        "confirm_worktree_ownership",
    ];
    for (needed, item) in [
        (unconfirmed, "confirm_trunk_branch_without_remote_head"),
        (differs, "confirm_trunk_differs_from_remote_default"),
        (!preserve.is_empty(), "decide_ignored_file_preservation"),
        (!hidden.is_empty(), "inspect_files_hidden_from_status"),
        (!outputs.is_empty(), "handle_external_build_output"),
    ] {
        if needed {
            manual.push(item);
        }
    }
    Ok((
        if reasons.is_empty() {
            CONDITIONAL
        } else {
            FAIL
        },
        json!({
            "worktree": worktree,
            "head": head,
            "trunk_branch": trunk_ref,
            "trunk": trunk,
            "ignored_to_review": preserve,
            "ignored_build_output": build,
            "hidden_from_status": hidden,
            "target_dirs": outputs,
            "reasons": reasons,
            "manual": manual,
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disk_gate::git_command;
    use std::collections::BTreeMap;
    use std::time::{Duration, SystemTime};

    fn contents(root: &Path) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
        let mut files = BTreeMap::new();
        let mut pending = vec![root.to_owned()];
        while let Some(dir) = pending.pop() {
            for entry in fs::read_dir(dir)? {
                let path = entry?.path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    files.insert(path.clone(), fs::read(path)?);
                }
            }
        }
        Ok(files)
    }

    #[test]
    fn cleanup_leaves_a_stale_index_alone() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let home = temp.path().canonicalize()?;
        // Git does not accept the verbatim prefix in worktree arguments.
        #[cfg(windows)]
        let home = PathBuf::from(
            home.to_str()
                .context("non-UTF8 temp")?
                .trim_start_matches(r"\\?\"),
        );
        let repo = home.join("origin");
        let tree = home.join("worktrees").join("node");
        fs::create_dir(&repo)?;
        fs::create_dir(home.join("worktrees"))?;
        let run = |dir: &Path, args: &[&str]| -> Result<String> {
            let out = git_command()
                .current_dir(dir)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", home.join("no-global"))
                .args(["-c", "user.name=Test", "-c", "user.email=test@example.org"])
                // Detached maintenance would change files on its own.
                .args(["-c", "maintenance.auto=false"])
                .args(args)
                .output()?;
            ensure!(out.status.success(), "git {args:?}: {out:?}");
            text(out.stdout)
        };
        run(&repo, &["init", "--template=", "-b", "main"])?;
        run(&repo, &["config", "core.autocrlf", "false"])?;
        fs::write(repo.join("a.txt"), "a\n")?;
        run(&repo, &["add", "-A"])?;
        run(&repo, &["commit", "-m", "base"])?;
        let path = tree.to_str().context("non-UTF8 path")?;
        run(&repo, &["worktree", "add", "-b", "feat/node", path])?;
        let head = run(&tree, &["rev-parse", "HEAD"])?;

        // Same content with another timestamp makes an ordinary status rewrite the index.
        fs::File::options()
            .write(true)
            .open(tree.join("a.txt"))?
            .set_modified(SystemTime::now() - Duration::from_secs(3600))?;
        let before = contents(&home)?;
        let (code, report) = cleanup(&repo, &tree, &head, None, &[])?;
        assert_eq!(code, CONDITIONAL, "{report}");
        let changed = |after: &BTreeMap<PathBuf, Vec<u8>>| -> Vec<PathBuf> {
            let paths: BTreeSet<_> = before.keys().chain(after.keys()).collect();
            let differs = paths
                .into_iter()
                .filter(|p| before.get(*p) != after.get(*p));
            differs.cloned().collect()
        };
        assert_eq!(changed(&contents(&home)?), Vec::<PathBuf>::new());

        // Prove that the index really was stale.
        run(&tree, &["status"])?;
        let index = repo.join(".git/worktrees/node/index");
        assert_eq!(changed(&contents(&home)?), [index]);
        Ok(())
    }

    #[test]
    fn a_nonempty_patch_without_an_id_has_no_answer() {
        assert_eq!(first_id("", false), None);
        assert_eq!(first_id("", true), Some(String::new()));
        assert_eq!(first_id("abc 000\n", false), Some("abc".into()));
    }

    #[test]
    fn a_file_in_a_folder_position_touches_the_pattern() {
        for (path, pattern, expected) in [
            ("src", "src/*/x.py", true),
            ("src/foo", "src/*/x.py", true),
            ("SRC/Foo", "src/f*/x.py", true),
            ("src/foo/x.py", "src/*/x.py", true),
            ("src/foo/y.py", "src/*/x.py", false),
            ("src/foo/x.py/z", "src/*/x.py", false),
            ("src/bar", "src/f*/x.py", false),
            ("lib/foo", "src/*/x.py", false),
            ("src/foo", "src/**/x.py", true),
            ("src/a/b", "src/**/x.py", true),
            ("lib/a", "src/**/x.py", false),
            ("src/a/lib", "src/*/lib/*.rs", true),
            ("src/ch", "src/chat/", false),
            ("src/chat", "./src/chat/", true),
        ] {
            assert_eq!(touches(path, pattern), expected, "{path} {pattern}");
        }
    }
}
