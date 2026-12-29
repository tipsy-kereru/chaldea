//! Disk evidence shared by worker, reviewer and DoD gates.
use crate::verification::{evaluate, Contract, Counts};
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::time::{Duration, SystemTime};
use wait_timeout::ChildExt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStatEntry {
    pub modified: SystemTime,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub struct WorktreeSnapshot {
    pub head_sha: String,
    pub dirty_hash: String,
    pub(crate) staged_digest: Option<[u8; 32]>,
    pub rev_id: String,
    pub changed_paths: BTreeSet<String>,
    pub file_stats: BTreeMap<String, FileStatEntry>,
    pub diff_check_ok: bool,
    pub diff_stat: String,
    pub git_ok: bool,
}

impl WorktreeSnapshot {
    pub(crate) fn content_changed(&self, prior: &Self) -> bool {
        self.changed_paths != prior.changed_paths
            || self.file_stats.len() != prior.file_stats.len()
            || self.file_stats.iter().any(|(path, file)| {
                prior
                    .file_stats
                    .get(path)
                    .is_none_or(|old| old.sha256 != file.sha256)
            })
    }
}

// A hook or parent shell may be pointing Git at a completely different checkout.
pub fn isolate_git(command: &mut Command) -> &mut Command {
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_NAMESPACE",
        "GIT_PREFIX",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
        "GIT_EXTERNAL_DIFF",
    ] {
        command.env_remove(name);
    }
    command
}

pub fn git_command() -> Command {
    let mut git = Command::new("git");
    isolate_git(&mut git);
    git
}

// Match subprocess.returncode and SQLite records created by 0.12.0.
pub fn exit_code(status: ExitStatus) -> i64 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return -i64::from(signal);
        }
    }
    let code = status.code().unwrap_or(-1);
    #[cfg(windows)]
    let code = code as u32;
    i64::from(code)
}

fn git(root: &Path, args: &[&str]) -> io::Result<Output> {
    git_at(root, args).output()
}

pub(crate) fn git_at(root: &Path, args: &[&str]) -> Command {
    let mut command = git_command();
    // Reading evidence must not refresh the checkout's index.
    command.env("GIT_OPTIONAL_LOCKS", "0").args([
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.hooksPath=/dev/null",
    ]);
    // Flags follow the subcommand directly so a caller's `--` cannot turn them into paths.
    if let Some(("diff", rest)) = args.split_first().map(|(first, rest)| (*first, rest)) {
        command.args(["diff", "--no-ext-diff", "--no-textconv"]);
        command.args(rest);
    } else {
        command.args(args);
    }
    command.current_dir(root);
    command
}

fn relative(raw: &str) -> bool {
    !raw.contains(['\0', '\\'])
        && raw.as_bytes().get(1) != Some(&b':')
        && raw.split('/').all(|s| !matches!(s, "" | "." | ".."))
}

fn porcelain(raw: &[u8]) -> Result<(BTreeSet<String>, BTreeSet<&str>)> {
    let mut deleted = BTreeSet::new();
    let mut paths = BTreeSet::new();
    let mut fields = raw.split(|&c| c == 0);
    while let Some(entry) = fields.next() {
        if entry.is_empty() {
            break;
        }
        ensure!(entry.len() >= 4 && entry[2] == b' ', "invalid git status");
        let path = std::str::from_utf8(&entry[3..])?;
        paths.insert(path.to_owned());
        if entry[..2].contains(&b'D') {
            deleted.insert(path);
        }
        if entry[..2].iter().any(|c| matches!(c, b'R' | b'C')) {
            let original = fields.next().context("missing original path")?;
            let original = std::str::from_utf8(original)?;
            paths.insert(original.to_owned());
            if entry[..2].contains(&b'R') {
                deleted.insert(original);
            }
        }
    }
    ensure!(paths.iter().all(|p| relative(p)), "unsafe git path");
    Ok((paths, deleted))
}

// Never open a file through a redirected parent, even for an otherwise allowed path.
pub(crate) fn parents_present(root: &Path, rel: &str) -> Result<bool> {
    let mut path = root.to_path_buf();
    let mut parts = rel.split('/').peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            break;
        }
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(meta) => {
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    ensure!(
                        meta.file_attributes() & 0x400 == 0,
                        "redirected parent: {rel}"
                    );
                }
                if meta.is_file() {
                    return Ok(false); // Deleted child below a directory replaced by a file.
                }
                ensure!(meta.is_dir(), "unsafe path ancestor: {rel}");
            }
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(true)
}

pub fn snapshot_worktree(root: &Path) -> Result<WorktreeSnapshot> {
    let head = git(root, &["rev-parse", "--show-prefix", "HEAD"])?;
    let status = git(
        root,
        &[
            "status",
            "--porcelain=v1",
            "--ignore-submodules=none",
            "-z",
            "-uall",
        ],
    )?;
    let head_sha = if head.status.success() {
        let (prefix, sha) = std::str::from_utf8(&head.stdout)?
            .split_once('\n')
            .context("Missing Git worktree prefix")?;
        ensure!(
            prefix.trim_end_matches('\r').is_empty(),
            "Worktree must be the Git repository root"
        );
        sha.trim()
    } else {
        "GIT_ERROR"
    }
    .to_owned();
    let (changed_paths, deleted) = porcelain(&status.stdout)?;
    let mut git_ok = head.status.success() && status.status.success();
    let mut hash = Sha256::new();
    hash.update(&head_sha);
    let mut staged_digest = None;
    // Preserve the 0.12.0 digest framing: interrupted runs compare these IDs after resume.
    for (label, args) in [
        ("UNSTAGED", &["diff", "--binary"][..]),
        ("STAGED", &["diff", "--cached", "--binary"][..]),
    ] {
        let diff = git(root, args)?;
        git_ok &= diff.status.success();
        if label == "STAGED" && !diff.stdout.is_empty() {
            staged_digest = Some(Sha256::digest(&diff.stdout).into());
        }
        hash.update([0]);
        hash.update(label);
        hash.update([0]);
        hash.update(diff.stdout);
    }
    let stat = git(root, &["diff", "--stat"])?;
    git_ok &= stat.status.success();
    let diff_stat = String::from_utf8_lossy(&stat.stdout).trim().to_owned();
    let diff_check_ok = git_ok
        && git(root, &["diff", "--check"])?.status.success()
        && git(root, &["diff", "--cached", "--check"])?
            .status
            .success();
    let mut file_stats = BTreeMap::new();
    for rel in &changed_paths {
        let full = root.join(rel);
        hash.update(b"\0PATH\0");
        hash.update(rel);
        if !parents_present(root, rel)? {
            hash.update(b"\0ABSENT\0");
            continue;
        }
        let meta = match fs::symlink_metadata(&full) {
            Ok(meta) => meta,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                hash.update(b"\0ABSENT\0");
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        // Git reports a deleted tracked file and its replacement's children separately.
        if meta.is_dir() {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                ensure!(
                    meta.file_attributes() & 0x400 == 0,
                    "redirected directory: {rel}"
                );
            }
            // A dirty gitlink exposes only its commit, not the changing files underneath.
            if !deleted.contains(rel.as_str())
                || !matches!(fs::symlink_metadata(full.join(".git")), Err(e) if e.kind() == ErrorKind::NotFound)
            {
                git_ok = false;
                continue;
            }
            hash.update(b"\0ABSENT\0");
            continue;
        }
        let sha256 = if meta.is_symlink() {
            let link = fs::read_link(&full)?;
            let target = link.to_str().context("non-UTF8 symlink target")?;
            hash.update(b"\0SYMLINK\0");
            hash.update(target);
            format!(
                "{:x}",
                Sha256::new()
                    .chain_update(b"symlink:")
                    .chain_update(target)
                    .finalize()
            )
        } else {
            ensure!(meta.is_file(), "unsupported worktree entry: {rel}");
            let mut digest = Sha256::new();
            io::copy(&mut File::open(&full)?, &mut digest)?;
            let hex = format!("{:x}", digest.finalize());
            hash.update(b"\0FILE\0");
            hash.update(&hex);
            hex
        };
        file_stats.insert(
            rel.clone(),
            FileStatEntry {
                modified: meta.modified()?,
                size: meta.len(),
                sha256,
            },
        );
    }
    let dirty_hash = format!("{:x}", hash.finalize());
    let rev_id = format!("{head_sha}:{}", &dirty_hash[..16]);
    Ok(WorktreeSnapshot {
        head_sha,
        dirty_hash,
        staged_digest,
        rev_id,
        changed_paths,
        file_stats,
        diff_check_ok: git_ok && diff_check_ok,
        diff_stat,
        git_ok,
    })
}

// Git splits the alternates variable on ':' or ';' unless an entry is C-quoted.
fn alternate_path(path: &str) -> String {
    if !path.contains([':', ';', '"', '\\']) {
        return path.to_owned();
    }
    format!("\"{}\"", path.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Tree that committing everything in `snapshot` produces, with the same untracked and ignore
/// rules. The index copy and new objects stay in a temporary folder, so neither the checkout's
/// index nor its object store changes.
pub fn tree_id(root: &Path, snapshot: &WorktreeSnapshot) -> Result<String> {
    let paths = git(
        root,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "index",
            "--git-path",
            "objects",
        ],
    )?;
    ensure!(paths.status.success(), "cannot locate the Git index");
    let paths = String::from_utf8(paths.stdout)?;
    let mut paths = paths.lines();
    let index = paths.next().context("missing index path")?;
    let objects = paths.next().context("missing object path")?;
    let temp = tempfile::tempdir()?;
    let copy = temp.path().join("index");
    match fs::metadata(index) {
        Ok(meta) => {
            fs::copy(index, &copy)?;
            // Git rereads files at least as new as the index; a newer copy would hide a late edit.
            File::options()
                .write(true)
                .open(&copy)?
                .set_modified(meta.modified()?)?;
        }
        // Nothing was ever staged: Git starts from an empty index.
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let store = temp.path().join("objects");
    fs::create_dir(&store)?;
    let run = |args: &[&str]| -> Result<Vec<u8>> {
        // A split index would write its shared part next to the real one.
        let output = git_at(root, &["-c", "core.splitIndex=false"])
            .args(args)
            .env("GIT_INDEX_FILE", &copy)
            .env("GIT_OBJECT_DIRECTORY", &store)
            .env("GIT_ALTERNATE_OBJECT_DIRECTORIES", alternate_path(objects))
            .stdin(Stdio::null())
            .output()?;
        ensure!(output.status.success(), "cannot compute the worktree tree");
        Ok(output.stdout)
    };
    run(&["add", "-A"])?;
    let tree = String::from_utf8(run(&["write-tree"])?)?.trim().to_owned();
    let after = snapshot_worktree(root)?;
    ensure!(
        snapshot.git_ok && after.git_ok && after.rev_id == snapshot.rev_id,
        "Worktree changed while its tree was computed"
    );
    Ok(tree)
}

pub fn verify_two_stable_observations(
    root: &Path,
    interval: Duration,
) -> Result<(bool, WorktreeSnapshot, WorktreeSnapshot)> {
    let (stable, first, second) = observe_pair(root, interval)?;
    Ok((stable && second.diff_check_ok, first, second))
}

pub(crate) fn observe_pair(
    root: &Path,
    interval: Duration,
) -> Result<(bool, WorktreeSnapshot, WorktreeSnapshot)> {
    observe(root, || std::thread::sleep(interval))
}

pub(crate) fn observe(
    root: &Path,
    wait: impl FnOnce(),
) -> Result<(bool, WorktreeSnapshot, WorktreeSnapshot)> {
    let first = snapshot_worktree(root)?;
    wait();
    let second = snapshot_worktree(root)?;
    // A reproducible diff --check failure is still a stable observation.
    let stable = first.git_ok
        && second.git_ok
        && first.diff_check_ok == second.diff_check_ok
        && first.dirty_hash == second.dirty_hash
        && first.file_stats == second.file_stats
        && first.changed_paths == second.changed_paths;
    Ok((stable, first, second))
}

// Plans and direct runtime launches must accept the same rooted D025 patterns.
pub fn valid_allowed_path(mut path: &str) -> bool {
    while let Some(rest) = path.strip_prefix("./").or_else(|| path.strip_prefix(".\\")) {
        path = rest;
    }
    let path = path.strip_suffix(['/', '\\']).unwrap_or(path);
    !path.contains(':')
        && !path.chars().any(char::is_control)
        && path.split(['/', '\\']).all(|part| {
            !matches!(part.trim(), "" | "." | "..")
                && !part.eq_ignore_ascii_case(".git")
                && (!part.contains(['*', '?', '[']) || glob::Pattern::new(part).is_ok())
        })
}

pub(crate) fn matches_allowed(rel: &str, pattern: &str) -> bool {
    let pattern = pattern.replace('\\', "/");
    let pattern = pattern.trim_start_matches("./");
    let rel = rel.trim_start_matches("./");
    if !relative(rel) || !relative(pattern.strip_suffix('/').unwrap_or(pattern)) {
        return false;
    }
    if pattern.ends_with('/') {
        return rel.starts_with(pattern);
    }
    if rel == pattern
        || rel
            .strip_prefix(pattern)
            .is_some_and(|r| r.starts_with('/'))
    {
        return true;
    }
    if !pattern.contains(['*', '?', '[']) {
        return false;
    }
    // Match individual components, including zero components for **. This also prevents
    // Windows' case-insensitive filename matching from extending a worker's scope.
    let parts: Vec<_> = rel.split('/').collect();
    let mut matches = vec![false; parts.len() + 1];
    matches[0] = true;
    for segment in pattern.split('/') {
        if segment == "**" {
            for i in 1..matches.len() {
                matches[i] |= matches[i - 1];
            }
        } else {
            let Ok(pat) = glob::Pattern::new(segment) else {
                return false;
            };
            for i in (1..matches.len()).rev() {
                matches[i] = matches[i - 1] && pat.matches(parts[i - 1]);
            }
            matches[0] = false;
        }
    }
    matches[parts.len()]
}

pub fn check_allowed_paths(
    root: &Path,
    before: &WorktreeSnapshot,
    after: &WorktreeSnapshot,
    allowed: &[String],
    allow_commits: bool,
) -> Result<Vec<String>> {
    if !before.git_ok || !after.git_ok {
        return Ok(vec!["<git-status-failed>".into()]);
    }
    let root = root.canonicalize()?;
    let mut violations = Vec::new();
    let mut delta: BTreeSet<_> = before
        .changed_paths
        .union(&after.changed_paths)
        .filter(|p| {
            before.changed_paths.contains(*p) != after.changed_paths.contains(*p)
                || before.file_stats.get(*p) != after.file_stats.get(*p)
        })
        .cloned()
        .collect();
    if before.head_sha != after.head_sha {
        if !allow_commits {
            violations.push(format!(
                "<unauthorized-commit:{:.8}..{:.8}>",
                before.head_sha, after.head_sha
            ));
        }
        let changes = git(
            &root,
            &[
                "diff",
                "--no-renames",
                "--name-only",
                "-z",
                &before.head_sha,
                &after.head_sha,
            ],
        )?;
        if !changes.status.success() {
            violations.push("<git-diff-commit-failed>".into());
        }
        for name in changes.stdout.split(|&c| c == 0).filter(|s| !s.is_empty()) {
            delta.insert(std::str::from_utf8(name)?.to_owned());
        }
    }
    let permitted = |path: &str| allowed.iter().any(|pat| matches_allowed(path, pat));
    for rel in delta {
        if !relative(&rel) || !permitted(&rel) {
            violations.push(rel);
            continue;
        }
        match parents_present(&root, &rel) {
            Ok(true) => (),
            Ok(false) => continue,
            Err(_) => {
                violations.push(rel);
                continue;
            }
        }
        let path = root.join(&rel);
        match fs::symlink_metadata(&path) {
            Ok(m) if m.is_symlink() => {
                let Ok(target) = path.canonicalize() else {
                    violations.push(rel);
                    continue;
                };
                let Ok(local) = target.strip_prefix(&root) else {
                    violations.push(rel);
                    continue;
                };
                let target = local
                    .to_str()
                    .context("non-UTF8 symlink target")?
                    .replace(std::path::MAIN_SEPARATOR, "/");
                if !permitted(&target) {
                    violations.push(format!("{rel}->{target}"));
                }
            }
            Ok(m) if m.is_dir() => {
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if m.file_attributes() & 0x400 != 0 {
                        violations.push(rel);
                    }
                }
            }
            Ok(m) if !m.is_file() => violations.push(rel),
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()),
            _ => (),
        }
    }
    Ok(violations)
}

#[derive(Debug, serde::Serialize)]
pub struct CommandRunResult {
    pub command: Vec<String>,
    pub cwd: String,
    pub exit_code: i64,
    pub stdout: String,
    pub stderr: String,
    pub(crate) counts: Option<Counts>,
}

#[derive(Debug, serde::Serialize)]
pub struct DodResult {
    pub passed: bool,
    pub failure_sig: Option<String>,
    pub results: Vec<CommandRunResult>,
}

fn signature(res: &CommandRunResult) -> String {
    // Python splitlines(), including carriage-return progress and Unicode separators.
    const BREAKS: [char; 10] = [
        '\n', '\r', '\x0b', '\x0c', '\x1c', '\x1d', '\x1e', '\u{85}', '\u{2028}', '\u{2029}',
    ];
    let mut lines: Vec<_> = res
        .stderr
        .split(BREAKS)
        .chain(res.stdout.split(BREAKS))
        .rev()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .take(10)
        .collect();
    lines.reverse();
    let raw = format!(
        "{}|rc={}|{}",
        res.command.join(" "),
        res.exit_code,
        lines.join("\n")
    );
    format!("{:x}", Sha256::digest(raw))[..16].into()
}

fn execute(
    root: &Path,
    cmd: &[String],
    timeout: Duration,
    permit: &mut crate::resources::Permit,
    launch: impl FnOnce(&mut Command, &mut crate::resources::Permit) -> Result<io::Result<Child>>,
) -> Result<io::Result<Output>> {
    // File captures cannot deadlock a child with full pipes or be held open by grandchildren.
    let out = tempfile::tempfile()?;
    let err = tempfile::tempfile()?;
    let mut command = Command::new(&cmd[0]);
    isolate_git(&mut command)
        .env("CHALDEA_MANAGED_TURN", "1")
        .args(&cmd[1..])
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(out.try_clone()?)
        .stderr(err.try_clone()?);
    // Admission errors can also contain io::Error. Only the inner result is a command outcome.
    let child = launch(&mut command, permit)?;
    Ok(child.and_then(|child| collect_output(child, timeout, permit, out, err)))
}

fn collect_output(
    mut child: Child,
    timeout: Duration,
    permit: &mut crate::resources::Permit,
    mut out: File,
    mut err: File,
) -> io::Result<Output> {
    use std::io::{Read, Seek};
    let status = match child.wait_timeout(timeout) {
        Ok(Some(status)) => status,
        other => {
            let _ = child.kill();
            child.wait()?;
            permit.finished();
            other?;
            return Err(io::Error::new(ErrorKind::TimedOut, "DoD command timed out"));
        }
    };
    permit.finished();
    let capture = |file: &mut File| -> io::Result<Vec<u8>> {
        file.rewind()?;
        let mut bytes = Vec::new();
        const LIMIT: u64 = 4 * 1024 * 1024;
        file.take(LIMIT + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > LIMIT {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Verification output exceeds limit",
            ));
        }
        Ok(bytes)
    };
    Ok(Output {
        status,
        stdout: capture(&mut out)?,
        stderr: capture(&mut err)?,
    })
}

pub fn run_dod_commands(
    root: &Path,
    commands: &[Vec<String>],
    timeout: Duration,
) -> Result<DodResult> {
    if commands.iter().any(Vec::is_empty) {
        return Ok(DodResult {
            passed: false,
            failure_sig: Some("empty-command".into()),
            results: vec![],
        });
    }
    run_checks(root, &Contract::legacy(commands), timeout)
}

pub fn run_checks(root: &Path, contract: &Contract, timeout: Duration) -> Result<DodResult> {
    contract.validate()?;
    run_guarded_dod(
        root,
        contract,
        timeout,
        None,
        || Ok(crate::resources::Permit::default()),
        |cmd, _| Ok(cmd.spawn()),
    )
    .map(|(result, _)| result)
}

pub(crate) fn run_guarded_dod(
    root: &Path,
    contract: &Contract,
    timeout: Duration,
    candidate: Option<&str>,
    mut reserve: impl FnMut() -> Result<crate::resources::Permit>,
    mut launch: impl FnMut(&mut Command, &mut crate::resources::Permit) -> Result<io::Result<Child>>,
) -> Result<(DodResult, Option<crate::resources::Permit>)> {
    let mut results = Vec::new();
    for check in &contract.checks {
        let command = &check.argv;
        let mut permit = reserve()?;
        let output = execute(root, command, timeout, &mut permit, &mut launch)?;
        // Audit before another cooperating writer can acquire this worktree.
        if let Some(rev) = candidate {
            let failure = match snapshot_worktree(root) {
                Ok(post) if !post.git_ok => Some("dod-audit-failed"),
                Ok(post) if post.rev_id != rev => Some("dod-mutated-worktree"),
                Ok(_) => None,
                Err(error) => {
                    eprintln!("Post-command worktree audit failed: {error}");
                    Some("dod-audit-failed")
                }
            };
            if let Some(reason) = failure {
                return Ok((
                    DodResult {
                        passed: false,
                        failure_sig: Some(reason.into()),
                        results,
                    },
                    Some(permit),
                ));
            }
        }
        let Ok(output) = output else {
            return Ok((
                DodResult {
                    passed: false,
                    failure_sig: Some("unknown-exit".into()),
                    results,
                },
                Some(permit),
            ));
        };
        let exit_code = exit_code(output.status);
        let (Ok(stdout), Ok(stderr)) = (
            String::from_utf8(output.stdout),
            String::from_utf8(output.stderr),
        ) else {
            return Ok((
                DodResult {
                    passed: false,
                    failure_sig: Some("missing-evidence".into()),
                    results,
                },
                Some(permit),
            ));
        };
        let mut res = CommandRunResult {
            command: command.clone(),
            cwd: root.display().to_string(),
            exit_code,
            stdout,
            stderr,
            counts: None,
        };
        let failure_sig = if !output.status.success() {
            Some(signature(&res))
        } else {
            match evaluate(check, &res.stdout, &res.stderr) {
                Ok(counts) => {
                    res.counts = Some(counts);
                    None
                }
                Err(reason) => Some(reason.into()),
            }
        };
        results.push(res);
        if failure_sig.is_some() {
            // The supervisor holds this command's marker until the failure receipt commits.
            return Ok((
                DodResult {
                    passed: false,
                    failure_sig,
                    results,
                },
                Some(permit),
            ));
        }
    }
    Ok((
        DodResult {
            passed: true,
            failure_sig: None,
            results,
        },
        None,
    ))
}

#[cfg(test)]
mod tests;
