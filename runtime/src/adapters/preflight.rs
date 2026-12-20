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
        .communicate(None, timeout, None, None, None)?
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
        role == "worker",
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
        role == "worker",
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
        role == "worker",
        worktree,
        None,
        check_auth,
        default_runner,
    )
}

pub fn probe_omp_capabilities(role: &str, worktree: &Path, check_auth: bool) -> PreflightResult {
    probe(
        Harness::Omp,
        role,
        role == "worker",
        worktree,
        None,
        check_auth,
        default_runner,
    )
}

fn omp_version(text: &str) -> Option<(u32, u32, u32)> {
    let mut parts = text.trim().strip_prefix("omp/")?.split('.');
    let mut number = || {
        let part = parts.next()?;
        if !part.bytes().all(|b| b.is_ascii_digit()) || (part.len() > 1 && part.starts_with('0')) {
            return None;
        }
        part.parse().ok()
    };
    let version = (number()?, number()?, number()?);
    parts.next().is_none().then_some(version)
}

// Only declarations count: descriptions and examples also mention flags and tool names.
fn omp_advertises(help: &str, capability: &str) -> bool {
    let section = if capability.starts_with("--") {
        "FLAGS"
    } else {
        "Built-in Tools (names accepted by --tools):"
    };
    let mut lines = help.lines();
    if !lines.any(|line| line.trim() == section) {
        return false;
    }
    lines
        .take_while(|line| line.is_empty() || line.starts_with(char::is_whitespace))
        .any(|line| {
            let line = line.trim_start();
            let line = line
                .strip_prefix("-p, ")
                .or_else(|| line.strip_prefix("-r, "))
                .unwrap_or(line);
            let Some((name, description)) = line.split_once(char::is_whitespace) else {
                return false;
            };
            if name != capability {
                return false;
            }
            let description = description.trim();
            let mut values = description.split([' ', ',', '(', ')', '|']);
            match name {
                "--mode=<value>" => values.any(|value| value == "json"),
                "--approval-mode=<value>" => values.any(|value| value == "yolo"),
                "--no-tools" => {
                    description
                        == concat!(
                            "Allow only the built-in tools named in --tools; ",
                            "load no MCP, LSP, extensions, custom tools or memory"
                        )
                }
                _ => true,
            }
        })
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
    writable: bool,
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
    if !matches!(role, "worker" | "reviewer") {
        return result(
            false,
            "Unsupported role; expected worker or reviewer".into(),
        );
    }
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
    if kind == Harness::Omp {
        let version = match run(&["--version"]) {
            Ok(output) => output,
            Err(rc) => return result(false, format!("omp --version failed ({rc})")),
        };
        if !omp_version(&version.stdout).is_some_and(|v| v >= (19, 6, 1)) {
            return result(
                false,
                "Expected omp --version to report omp/19.6.1 or newer".into(),
            );
        }
    }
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
        Harness::Omp => &[
            "--print",
            "--mode=<value>",
            "--model=<value>",
            "--thinking=<value>",
            "--no-tools",
            "--tools=<value>",
            "--no-extensions",
            "--no-skills",
            "--no-rules",
            "--no-context-files",
            "--no-title",
            "--offline",
            "--no-lsp",
            "--no-pty",
            "--no-prewalk",
            "--max-time=<value>",
            "--max-cost=<value>",
            "--session-id=<value>",
            "--resume=<value>",
            "--session-dir=<value>",
            "--approval-mode=<value>",
            "read",
            "grep",
            "glob",
        ],
    };
    let extra: &[&str] = match (kind, writable) {
        (Harness::Claude, true) => &[
            "--restricted",
            "--strict-mcp-config",
            "--tools",
            "--allowedTools",
            "dontAsk",
        ],
        (Harness::Claude, false) => &["--restricted", "--strict-mcp-config", "--tools"],
        (Harness::Omp, true) => &["edit", "write"],
        _ => &[],
    };
    let advertised = |flag: &str| {
        if kind == Harness::Omp {
            omp_advertises(&output.stdout, flag) || omp_advertises(&output.stderr, flag)
        } else if kind == Harness::Claude {
            [&output.stdout, &output.stderr].iter().any(|text| {
                text.split(|c: char| c.is_whitespace() || ",\"()".contains(c))
                    .any(|token| token == flag)
            })
        } else {
            output.stdout.contains(flag) || output.stderr.contains(flag)
        }
    };
    let missing: Vec<_> = required
        .iter()
        .chain(extra)
        .copied()
        .filter(|flag| !advertised(flag))
        .collect();
    if !missing.is_empty() {
        if kind == Harness::Omp {
            return result(
                false,
                format!(
                    "Installed omp lacks required capabilities: {}",
                    missing.join(", ")
                ),
            );
        }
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
        if !advertised("read-only") || (writable && !advertised("workspace-write")) {
            return result(false, "Missing required Codex sandbox mode".into());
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
            Harness::Omp => {
                return result(
                    false,
                    "omp has no reliable offline authentication check".into(),
                )
            }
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
        Harness::Claude => format!("claude verified for unattended role={role} (restricted tools; {})", if writable { "path rules for authorized writes" } else { "read-only" }),
        Harness::Codex => format!("codex exec verified for unattended role={role} (-s {})", if writable { "workspace-write" } else { "read-only" }),
        Harness::Agy => format!("agy verified for unattended role={role} (--settings deny rules + --sandbox supported)"),
        Harness::Omp => format!("omp verified for unattended role={role} (restricted built-in tools; authentication not checked)"),
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(crate) const HELP: &str = "FLAGS
  -p, --print            Non-interactive mode
      --mode=<value>     Output mode: text (default), json, rpc
      --model=<value>    Model to use
      --thinking=<value> Set thinking level
      --no-tools         Allow only the built-in tools named in --tools; load no MCP, LSP, extensions, custom tools or memory
      --tools=<value>    Comma-separated built-in or extension tool names
      --no-extensions    Disable extension discovery
      --no-skills        Disable skills
      --no-rules         Disable rules
      --no-context-files Disable context files
      --no-title         Disable title generation
      --offline          Restrict auxiliary services
      --no-lsp           Disable LSP
      --no-pty           Disable PTY
      --no-prewalk       Disable prewalk
      --max-time=<value> Stop after this duration
      --max-cost=<value> Stop at this cost
      --session-id=<value> Open by ID
  -r, --resume=<value>   Resume a session
      --session-dir=<value> Directory for session storage
      --approval-mode=<value> Override approval mode (always-ask|write|yolo)

EXAMPLES
  omp --print --model example

Built-in Tools (names accepted by --tools):
  read  - Read files
  grep  - Search text
  glob  - Find files
  edit  - Edit files
  write - Create files";

    fn check(role: &str, auth: bool, version: &str, help: &str, failed: &str) -> PreflightResult {
        let binary = env::current_exe().unwrap();
        probe(
            Harness::Omp,
            role,
            role == "worker",
            Path::new("."),
            binary.to_str(),
            auth,
            |_, args, _| {
                let text = match args {
                    ["--version"] => version,
                    ["--help"] => help,
                    _ => panic!("unexpected omp command: {args:?}"),
                };
                Ok(Captured {
                    code: i64::from(args[0] == failed),
                    stdout: text.into(),
                    stderr: String::new(),
                })
            },
        )
    }

    #[test]
    fn omp_requires_supported_version_and_successful_probes() {
        for version in ["omp/19.6.1", "omp/19.10.0\n", "omp/20.0.0"] {
            let result = check("worker", false, version, HELP, "");
            assert!(result.ok && result.supports_unattended, "{}", result.reason);
        }
        for version in ["omp/19.6.0", "omp/19.6.1-rc", "omp/20", "other/20.0.0"] {
            assert!(!check("worker", false, version, HELP, "").ok, "{version}");
        }
        for failed in ["--version", "--help"] {
            assert!(!check("worker", false, "omp/19.6.1", HELP, failed).ok);
        }
    }

    #[test]
    fn omp_requires_exact_declarations_and_restricted_tool_semantics() {
        for (from, to) in [
            ("--print ", "--print-thoughts "),
            ("--model=", "--models="),
            ("--tools=", "--other="),
            ("--no-context-files", "--no-context-files-old"),
            ("json,", "jsonl,"),
            ("|yolo)", "|not-yolo)"),
            ("Allow only", "Allow"),
            ("load no MCP", "load MCP"),
            ("  read ", "  read_url "),
            ("  grep ", "  ast_grep "),
            ("  glob ", "  glob_all "),
        ] {
            let help = HELP.replace(from, to);
            let result = check("reviewer", false, "omp/19.6.1", &help, "");
            assert!(!result.ok && !result.supports_unattended, "{from}");
        }
    }

    #[test]
    fn omp_requires_write_tools_only_for_workers_and_refuses_unproven_auth() {
        for tool in ["  edit ", "  write "] {
            let help = HELP.replace(tool, "  other ");
            assert!(check("reviewer", false, "omp/19.6.1", &help, "").ok);
            assert!(!check("worker", false, "omp/19.6.1", &help, "").ok);
        }
        assert!(!check("coordinator", false, "omp/19.6.1", HELP, "").ok);
        let auth = check("worker", true, "omp/19.6.1", HELP, "");
        assert!(!auth.ok && !auth.supports_unattended);
        assert!(auth.reason.contains("offline authentication"));
    }
}
