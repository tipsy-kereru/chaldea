//! Approved input and the manager's libtest evidence decoder. No worker-provided receipts.
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, path::Path, sync::LazyLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckKind {
    Build,
    Typecheck,
    Lint,
    Test,
    E2e,
    Formal,
    Metric,
    Command,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub id: String,
    pub kind: CheckKind,
    pub argv: Vec<String>,
    #[serde(default)]
    pub minimum_executed: u32,
    #[serde(default)]
    pub required_tests: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Replacement {
    pub revision: String,
    pub reason: String,
    pub substitute: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuppressionRule {
    TestSelection,
    Lint,
    FailureMask,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exception {
    pub rule: SuppressionRule,
    pub path: String,
    pub line: u32,
    pub sha256: String,
    pub reason: String,
    pub approved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SuppressionPolicy {
    pub enforce: BTreeSet<SuppressionRule>,
    #[serde(default)]
    pub exceptions: Vec<Exception>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contract {
    pub version: u8,
    pub checks: Vec<Check>,
    #[serde(default)]
    pub protected_paths: Vec<String>,
    #[serde(default)]
    pub forbidden_imports: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suppression_policy: Option<SuppressionPolicy>,
    #[serde(default)]
    pub replacement: Option<Replacement>,
}

pub(crate) fn test_command(argv: &[String]) -> bool {
    let name = argv
        .first()
        .and_then(|s| Path::new(s).file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let exe = name
        .strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".cmd"))
        .unwrap_or(name);
    let mut args = argv.iter().skip(1).map(String::as_str);
    match exe {
        "pytest" | "jest" | "vitest" | "playwright" => true,
        "node" | "nodejs" => {
            while let Some(arg) = args.next() {
                match arg {
                    "--test" | "--test=true" => return true,
                    "--" | "-" | "-e" | "--eval" | "-p" | "--print" => return false,
                    "-r"
                    | "--require"
                    | "--import"
                    | "--loader"
                    | "--experimental-loader"
                    | "--conditions"
                    | "-C"
                    | "--env-file"
                    | "--env-file-if-exists"
                    | "--test-reporter"
                    | "--test-reporter-destination"
                    | "--test-name-pattern"
                    | "--test-skip-pattern"
                    | "--test-concurrency"
                    | "--test-timeout"
                    | "--test-shard"
                    | "--test-isolation"
                    | "--experimental-test-isolation" => {
                        args.next();
                    }
                    s if s.starts_with('-') => continue,
                    _ => return false,
                }
            }
            false
        }
        s if matches!(s, "python" | "python3" | "py") || s.starts_with("python3.") => {
            while let Some(arg) = args.next() {
                match arg {
                    "-W" | "-X" | "--check-hash-based-pycs" => {
                        args.next();
                    }
                    "--" | "-" | "-c" => return false,
                    s if s.starts_with('-') => {
                        let opts = s[1..].trim_start_matches([
                            'b', 'B', 'd', 'E', 'i', 'I', 'O', 'P', 'q', 's', 'S', 'u', 'v', 'x',
                        ]);
                        if let Some(module) = opts.strip_prefix('m') {
                            let module = if module.is_empty() {
                                args.next().unwrap_or("")
                            } else {
                                module
                            };
                            return matches!(module, "unittest" | "pytest");
                        }
                    }
                    _ => return false,
                }
            }
            false
        }
        "cargo" | "npm" | "pnpm" | "go" | "yarn" | "dotnet" => {
            while let Some(arg) = args.next() {
                match arg {
                    "--workspace" | "-w" if exe == "npm" => {
                        args.next();
                    }
                    "--config" | "--color" | "--prefix" | "--cwd" | "--dir" | "-C" | "-Z"
                    | "--filter" | "-F" | "--userconfig" | "--registry" | "--loglevel"
                    | "--cache" | "--manifest-path" | "--target-dir" => {
                        args.next();
                    }
                    "test" => return true,
                    "run" | "run-script" if matches!(exe, "npm" | "pnpm" | "yarn") => {
                        return args.next() == Some("test")
                    }
                    s if s.starts_with(['-', '+']) => continue,
                    _ => return false,
                }
            }
            false
        }
        "rustc" => false,
        _ => args.any(|s| s == "--exact"),
    }
}

impl Contract {
    pub fn legacy(commands: &[Vec<String>]) -> Self {
        let checks = commands
            .iter()
            .enumerate()
            .map(|(i, argv)| {
                let test = test_command(argv);
                Check {
                    id: format!("check-{}", i + 1),
                    kind: if test {
                        CheckKind::Test
                    } else {
                        CheckKind::Command
                    },
                    argv: argv.clone(),
                    minimum_executed: u32::from(test),
                    required_tests: vec![],
                }
            })
            .collect();
        Self {
            version: 1,
            checks,
            protected_paths: vec![],
            forbidden_imports: vec![],
            suppression_policy: None,
            replacement: None,
        }
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1 && self.checks.len() <= 128,
            "Invalid verification version or size"
        );
        let mut ids = BTreeSet::new();
        for (index, check) in self.checks.iter().enumerate() {
            ensure!(
                (1..=64).contains(&check.id.len())
                    && check
                        .id
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
                    && ids.insert(&check.id),
                "Invalid or duplicate check ID"
            );
            ensure!(
                check.argv.first().is_some_and(|s| !s.trim().is_empty())
                    && check.argv.iter().all(|s| !s.contains('\0')),
                "Invalid verification argv"
            );
            let tests = matches!(check.kind, CheckKind::Test | CheckKind::E2e);
            ensure!(
                tests || !test_command(&check.argv),
                "Test command needs execution evidence"
            );
            ensure!(
                tests == (check.minimum_executed > 0) && (tests || check.required_tests.is_empty()),
                "Invalid test minimum or IDs"
            );
            ensure!(
                check.kind != CheckKind::Metric || index + 1 == self.checks.len(),
                "Metric must be final"
            );
            let mut names = BTreeSet::new();
            ensure!(
                check.required_tests.len() <= 256
                    && check
                        .required_tests
                        .iter()
                        .all(|s| (1..=256).contains(&s.len())
                            && s.trim() == s
                            && !s.chars().any(char::is_control)
                            && names.insert(s)),
                "Invalid required tests"
            );
        }
        ensure!(
            self.protected_paths.len() <= 128
                && self
                    .protected_paths
                    .iter()
                    .all(|p| crate::disk_gate::valid_allowed_path(p)
                        && !p.contains('*')
                        && !p.ends_with('/')),
            "Expected explicit protected files"
        );
        ensure!(
            self.forbidden_imports.len() <= 128
                && self
                    .forbidden_imports
                    .iter()
                    .all(|s| (1..=128).contains(&s.len())
                        && s.bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"@_./:-".contains(&c))),
            "Invalid dependency rule"
        );
        if let Some(policy) = &self.suppression_policy {
            let mut sites = BTreeSet::new();
            ensure!(
                !policy.enforce.is_empty() && policy.exceptions.len() <= 128,
                "Choose suppression rules and at most 128 scoped exceptions"
            );
            for e in &policy.exceptions {
                ensure!(
                    e.approved
                        && policy.enforce.contains(&e.rule)
                        && crate::disk_gate::valid_allowed_path(&e.path)
                        && !e.path.contains(['*', '?', '[', ']'])
                        && !e.path.ends_with('/')
                        && e.line > 0
                        && sites.insert((e.rule, &e.path, e.line))
                        && e.sha256.len() == 64
                        && e.sha256
                            .bytes()
                            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                        && !e.reason.trim().is_empty()
                        && e.reason.len() <= 512
                        && !e.reason.chars().any(char::is_control),
                    "Invalid suppression exception"
                );
            }
        }
        if let Some(r) = &self.replacement {
            ensure!(
                !r.reason.trim().is_empty()
                    && r.reason.len() <= 512
                    && !r.reason.chars().any(char::is_control)
                    && r.revision
                        .split_once(':')
                        .is_some_and(|(head, dirty)| matches!(head.len(), 40 | 64)
                            && dirty.len() == 16
                            && head
                                .bytes()
                                .chain(dirty.bytes())
                                .all(|c| c.is_ascii_hexdigit()))
                    && self.checks.iter().any(|c| c.id == r.substitute
                        && c.minimum_executed > 0
                        && !c.required_tests.is_empty()),
                "Expected revision, reason and named replacement test gate"
            );
        }
        Ok(())
    }

    pub fn compile(input: Option<Self>, commands: &[Vec<String>]) -> Result<Self> {
        let contract = match input {
            Some(c) => {
                ensure!(
                    !c.checks.is_empty()
                        && (commands.is_empty() || c.checks.iter().map(|c| &c.argv).eq(commands)),
                    "Conflicting or empty verification contract"
                );
                c
            }
            None => Self::legacy(commands),
        };
        contract.validate()?;
        Ok(contract)
    }
}

pub(crate) fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Counts {
    pub executed: u32,
    pub ignored: u32,
    pub required_passed: Vec<String>,
}

const MISSING: &str = "missing-evidence";
static SUMMARY: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
    r"^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out; finished in [0-9]+(?:\.[0-9]+)?s$"
).unwrap()
});

pub(crate) fn evaluate(check: &Check, stdout: &str, stderr: &str) -> Result<Counts, &'static str> {
    let mut result = Counts::default();
    if check.kind == CheckKind::Formal {
        let mut complete = false;
        for line in stdout.lines().chain(stderr.lines()) {
            if line.contains("declaration uses") && line.contains("sorry") {
                return Err("regression");
            }
            complete |= line.starts_with("Build completed successfully");
        }
        if !complete {
            return Err(MISSING);
        }
    }
    let required = check.minimum_executed > 0;
    // An unlabelled legacy test binary must not turn an empty selection into a pass.
    if !required
        && !(check.kind == CheckKind::Command
            && stdout.lines().any(|l| l.starts_with("test result:")))
    {
        return Ok(result);
    }
    let mut suite = None;
    let mut seen = false;
    let mut passed = BTreeSet::new();
    let mut ignored = BTreeSet::new();
    let mut matched = BTreeSet::new();
    for line in stdout.lines().filter(|l| !l.is_empty()) {
        if let Some(s) = line.strip_prefix("running ") {
            if suite.is_some() {
                return Err(MISSING);
            }
            let (n, label) = s.split_once(' ').ok_or(MISSING)?;
            let n = n.parse::<usize>().map_err(|_| MISSING)?;
            if label != (if n == 1 { "test" } else { "tests" }) {
                return Err(MISSING);
            }
            suite = Some(n);
        } else if line.starts_with("test result:") {
            let caps = SUMMARY.captures(line).ok_or(MISSING)?;
            let num = |i: usize| caps[i].parse::<usize>().map_err(|_| MISSING);
            if &caps[1] != "ok" || num(3)? != 0 {
                return Err("regression");
            }
            if suite.take() != Some(passed.len() + ignored.len())
                || num(2)? != passed.len()
                || num(4)? != ignored.len()
                || num(5)? != 0
            {
                return Err(MISSING);
            }
            result.executed += passed.len() as u32;
            result.ignored += ignored.len() as u32;
            seen = true;
            passed.clear();
            ignored.clear();
        } else if let Some(row) = line.strip_prefix("test ") {
            let (name, status) = row.rsplit_once(" ... ").ok_or(MISSING)?;
            if suite.is_none() || name.is_empty() || passed.contains(name) || ignored.contains(name)
            {
                return Err(MISSING);
            }
            let needed = check.required_tests.iter().any(|s| s == name);
            match status {
                "ok" => {
                    passed.insert(name);
                    if needed {
                        matched.insert(name);
                    }
                }
                "FAILED" => return Err("regression"),
                s if s == "ignored" || s.starts_with("ignored,") => {
                    if needed {
                        return Err("required-skip");
                    }
                    ignored.insert(name);
                }
                _ => return Err(MISSING),
            }
        } else {
            return Err(MISSING);
        }
    }
    if !seen || suite.is_some() {
        return Err(MISSING);
    }
    if result.executed == 0 && result.ignored == 0 {
        return Err("empty-selection");
    }
    if matched.len() != check.required_tests.len()
        || result.executed < check.minimum_executed.max(1)
    {
        return Err(MISSING);
    }
    result.required_passed.clone_from(&check.required_tests);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_runners_need_evidence_but_ordinary_arguments_are_not_subcommands() {
        for cmd in [
            "python -m unittest discover",
            "python3 -m pytest",
            "python -munittest discover",
            "python -Im unittest discover",
            "pnpm -w test",
            "python3.12 -X dev -mpytest",
            "node --test",
            "node --require ./setup.cjs --test",
            "node -r ./setup.cjs --import ./register.mjs --test",
            "npm --workspace frontend test",
            "npm.cmd -w frontend run test",
            "pnpm --filter frontend test",
            "cargo +stable --locked test",
            "npm run test",
            "go test ./...",
        ] {
            let c = Contract::legacy(&[cmd.split_whitespace().map(String::from).collect()]);
            assert_eq!(
                evaluate(&c.checks[0], "", "Ran 0 tests"),
                Err(MISSING),
                "{cmd}"
            );
        }
        for cmd in [
            "cargo check --target-dir test",
            "npm run build test",
            "node script.js --test",
            "node --require ./setup.cjs script.js --test",
            "python script.py -m unittest",
            "npm --workspace test run build",
        ] {
            let c = Contract::legacy(&[cmd.split_whitespace().map(String::from).collect()]);
            assert_eq!(c.checks[0].kind, CheckKind::Command, "{cmd}");
        }
    }

    #[test]
    fn require_actual_named_tests_and_consistent_counts() {
        let mut c = Contract::legacy(&[vec!["cargo".into(), "test".into()]]);
        let check = &mut c.checks[0];
        check.required_tests.push("add".into());
        let ok = "running 1 test\ntest add ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n";
        assert_eq!(evaluate(check, ok, "").unwrap().executed, 1);
        for bad in [
            String::new(),
            ok.replace("1 passed", "2 passed"),
            ok.replace("add", "subtract"),
            ok.replace("1 test", "3 tests"),
            ok.replace(" ... ok", " ... huh"),
            format!("{ok}running 1 test"),
        ] {
            assert_eq!(evaluate(check, &bad, ""), Err(MISSING));
        }
        assert_eq!(
            evaluate(check, &ok.replace(" ... ok", " ... ignored"), ""),
            Err("required-skip")
        );
        assert_eq!(
            evaluate(check, &ok.replace(" ... ok", " ... FAILED"), ""),
            Err("regression")
        );
        check.kind = CheckKind::Command;
        check.minimum_executed = 0;
        check.required_tests.clear();
        assert!(c.validate().is_err());
    }

    #[test]
    fn formal_receipt_needs_finished_proofs_not_silent_success() {
        let mut c = Contract::legacy(&[vec!["lake".into(), "build".into()]]);
        let check = &mut c.checks[0];
        check.kind = CheckKind::Formal;
        let ok = "Build completed successfully (3 jobs).";
        assert!(evaluate(check, ok, "").is_ok());
        assert_eq!(
            evaluate(check, ok, "warning: declaration uses `sorry`"),
            Err("regression")
        );
        assert_eq!(evaluate(check, "", ""), Err(MISSING));
        check.kind = CheckKind::Lint;
        assert!(evaluate(check, "", "").is_ok());
    }
}
