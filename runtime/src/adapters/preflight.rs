use super::{
    child::{Captured, OwnedChild},
    Harness, PreflightResult,
};
use anyhow::{anyhow, Result};
use std::{
    env,
    path::{Path, PathBuf},
    time::Duration,
};

pub fn run_capture(binary: &str, args: &[&str], cwd: &Path, timeout: Duration) -> Result<Captured> {
    OwnedChild::spawn(binary, args, cwd)?
        .communicate(None, timeout, None, None)?
        .ok_or_else(|| anyhow!("command timed out after {timeout:?}"))
}

pub(super) fn default_runner(binary: &str, args: &[&str], cwd: &Path) -> Result<Captured> {
    run_capture(binary, args, cwd, Duration::from_secs(20))
}

#[cfg(unix)]
fn locate(dir: &Path, name: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    let meta = path.metadata().ok()?;
    (meta.is_file() && meta.permissions().mode() & 0o111 != 0).then_some(path)
}

#[cfg(windows)]
fn locate(dir: &Path, name: &str) -> Option<PathBuf> {
    // npm often installs an extensionless POSIX shim next to the Windows .cmd launcher.
    let extensions = env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
    let suffixes = extensions.split(';').filter(|s| !s.is_empty());
    if suffixes.clone().any(|s| {
        name.get(name.len().saturating_sub(s.len())..)
            .is_some_and(|tail| tail.eq_ignore_ascii_case(s))
    }) {
        let path = dir.join(name);
        if path.is_file() {
            return Some(path);
        }
    }
    suffixes
        .map(|suffix| dir.join(format!("{name}{suffix}")))
        .find(|path| path.is_file())
}

pub fn resolve_binary(name: &str, explicit: Option<&str>) -> Option<String> {
    let name = explicit.filter(|s| !s.is_empty()).unwrap_or(name);
    let path = if explicit.is_some() && Path::new(name).is_file() {
        PathBuf::from(name)
    } else if Path::new(name).components().count() > 1 {
        locate(Path::new(""), name)?
    } else {
        env::split_paths(&env::var_os("PATH")?).find_map(|dir| locate(&dir, name))?
    };
    // Resolve before changing the child's cwd; never search an untrusted worktree implicitly.
    std::path::absolute(path)
        .ok()?
        .into_os_string()
        .into_string()
        .ok()
}

pub fn probe_claude_capabilities(role: &str, worktree: &Path, check_auth: bool) -> PreflightResult {
    probe(
        Harness::Claude,
        role,
        worktree,
        None,
        check_auth,
        default_runner,
    )
}
pub fn probe_codex_capabilities(role: &str, worktree: &Path, check_auth: bool) -> PreflightResult {
    probe(
        Harness::Codex,
        role,
        worktree,
        None,
        check_auth,
        default_runner,
    )
}
pub fn probe_agy_capabilities(role: &str, worktree: &Path, check_auth: bool) -> PreflightResult {
    probe(
        Harness::Agy,
        role,
        worktree,
        None,
        check_auth,
        default_runner,
    )
}

fn checked_output(result: Result<Captured>) -> Result<Captured, String> {
    match result {
        Ok(output) if output.code == 0 => Ok(output),
        Ok(output) => Err(output.code.to_string()),
        Err(_) => Err("exec-error".into()),
    }
}

pub(super) fn probe(
    kind: Harness,
    role: &str,
    worktree: &Path,
    binary: Option<&str>,
    check_auth: bool,
    mut runner: impl FnMut(&str, &[&str], &Path) -> Result<Captured>,
) -> PreflightResult {
    let name = kind.name();
    let result = |ok, reason| PreflightResult {
        ok,
        harness: name.into(),
        role: role.into(),
        reason,
        supports_unattended: ok,
    };
    if !worktree.is_dir() {
        return result(
            false,
            format!("Worktree does not exist: {}", worktree.display()),
        );
    }
    let Some(bin) = resolve_binary(name, binary) else {
        return result(false, format!("{name} executable not found on PATH"));
    };
    let mut run = |args: &[&str]| checked_output(runner(&bin, args, worktree));
    let help: &[&str] = if kind == Harness::Codex {
        &["exec", "--help"]
    } else {
        &["--help"]
    };
    let output = match run(help) {
        Ok(output) => output,
        Err(rc) => {
            return result(
                false,
                if kind == Harness::Codex {
                    format!("codex exec --help failed ({rc})")
                } else if rc == "exec-error" {
                    format!("{name} --help failed to execute or timed out")
                } else {
                    format!("{name} --help exited {rc}")
                },
            )
        }
    };
    let required: &[&str] = match kind {
        Harness::Claude => &[
            "--print",
            "--output-format",
            "--permission-mode",
            "--permission-prompts",
            "--disallowedTools",
            "--max-budget-usd",
            "--resume",
            "--verbose",
        ],
        Harness::Codex => &["--json", "--sandbox", "--cd", "resume"],
        Harness::Agy => &[
            "--input-format",
            "--output-format",
            "--mode",
            "--model",
            "--effort",
            "--resume",
            "--sandbox",
            "--settings",
            "--disable-slash-commands",
            "--print-timeout",
        ],
    };
    let extra: &[&str] = if kind == Harness::Claude && role == "reviewer" {
        &["--restricted", "--strict-mcp-config", "--tools"]
    } else {
        &[]
    };
    let advertised = |flag: &str| output.stdout.contains(flag) || output.stderr.contains(flag);
    let missing: Vec<_> = required
        .iter()
        .chain(extra)
        .copied()
        .filter(|flag| !advertised(flag))
        .collect();
    if !missing.is_empty() {
        let suffix = if kind == Harness::Codex {
            "exec"
        } else {
            "CLI"
        };
        return result(
            false,
            format!(
                "Installed {name} {suffix} lacks required unattended flags: {}",
                missing.join(", ")
            ),
        );
    }
    if kind == Harness::Codex {
        if role == "reviewer" && !advertised("read-only") {
            return result(
                false,
                "Installed codex exec does not advertise read-only sandbox for reviewer".into(),
            );
        }
        let resume = match run(&["exec", "resume", "--help"]) {
            Ok(output) => output,
            Err(rc) => return result(false, format!("codex exec resume --help failed ({rc})")),
        };
        if !["--json", "--config"]
            .iter()
            .all(|flag| resume.stdout.contains(flag) || resume.stderr.contains(flag))
        {
            return result(
                false,
                "Installed codex exec resume lacks --json or --config override support".into(),
            );
        }
    }
    if check_auth {
        let auth = match kind {
            Harness::Claude => ["auth", "status"],
            Harness::Codex => ["login", "status"],
            Harness::Agy => ["login", "--status"],
        };
        if let Err(rc) = run(&auth) {
            let remedy = if kind == Harness::Agy {
                "run `agy login`"
            } else {
                "login required"
            };
            return result(
                false,
                format!(
                    "{name} {} failed ({rc}); {remedy} before unattended run",
                    auth.join(" ")
                ),
            );
        }
    }
    result(true, match kind {
        Harness::Claude => format!("claude verified for unattended role={role} (--permission-prompts none supported)"),
        Harness::Codex => format!("codex exec verified for unattended role={role} (-s {})", if role == "reviewer" { "read-only" } else { "workspace-write" }),
        Harness::Agy => format!("agy verified for unattended role={role} (--settings deny rules + --sandbox supported)"),
    })
}
