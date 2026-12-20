//! Compare a candidate with the external admission inventory, never with a worker's last edit.
use crate::{
    disk_gate::{git_command, parents_present},
    verification::{digest, Contract, SuppressionRule},
};
use anyhow::{ensure, Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path, sync::LazyLock};

type Bag = BTreeMap<String, usize>;
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Inventory {
    tests: Bag,
    exceptions: Bag,
    gates: Bag,
    imports: Bag,
    pinned: BTreeMap<String, String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Clean,
    Replacement,
    Weakened,
    Dependency,
}

fn add(bag: &mut Bag, value: String) {
    *bag.entry(value).or_default() += 1;
}
fn contains(have: &Bag, required: &Bag) -> bool {
    required
        .iter()
        .all(|(key, count)| have.get(key).is_some_and(|v| v >= count))
}

static TEST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?ms)#\[\s*(?:\w+::)*test(?:\([^]]*\))?\s*\](?:\s*#\[[^]]+\])*\s*(?:pub\s+)?(?:async\s+)?fn\s+(\w+)|^\s*(?:async\s+)?def\s+(test\w*)\s*\(|\bfunc\s+(Test\w+)\s*\(|\b(?:it|test)(?:\.\w+)?\s*\(\s*["'`]([^"'`\n]+)"#).unwrap()
});
static RULES: LazyLock<[(SuppressionRule, Regex); 3]> = LazyLock::new(|| {
    use SuppressionRule::*;
    [
        (TestSelection, Regex::new(r"(?i)#\[\s*ignore\b|\b(?:test|describe|it)\s*\.\s*(?:skip|only|todo)\b|\b(?:xit|xtest|xdescribe|fit|fdescribe)\s*\(|@(?:pytest\.mark\.|unittest\.)?(?:skip|xfail|disabled|ignore)|--skip\b").unwrap()),
        (Lint, Regex::new(r"(?i)#\s*!?\s*\[\s*(?:allow|expect)\b|\b(?:eslint-disable|istanbul\s+ignore|nosemgrep|noqa|nolint|ts-ignore|ts-nocheck|type:\s*ignore|gitleaks:allow|nocover|coverage:ignore)").unwrap()),
        (FailureMask, Regex::new(r"(?i)--no-verify\b|continue-on-error:\s*true|\|\|\s*(?:true|exit\s+0)\b").unwrap()),
    ]
});
static IMPORT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?:\b(?:use|import|from|extern\s+crate|require|include)\s*(?:\(\s*)?["'<]?)([@\w./:-]+)"#).unwrap()
});
static LIMIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:threshold|coverage|fail[-_]under|minimum|budget|deny|forbid|branches|statements|functions|lines|strict|lints|warnings|rules)\b").unwrap()
});

// Mask Rust comments and literals before counting test declarations. Preserve
// line breaks so a removed declaration cannot be supplied by a commented copy.
fn rust_code(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains("#[") {
        return std::borrow::Cow::Borrowed(text);
    }
    let bytes = text.as_bytes();
    let mut out = None;
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        match &bytes[i..] {
            [b'/', b'/', ..] => i += text[i..].find('\n').unwrap_or(bytes.len() - i),
            [b'/', b'*', ..] => {
                let mut depth = 1;
                i += 2;
                while i < bytes.len() && depth > 0 {
                    match &bytes[i..] {
                        [b'/', b'*', ..] => {
                            depth += 1;
                            i += 2;
                        }
                        [b'*', b'/', ..] => {
                            depth -= 1;
                            i += 2;
                        }
                        _ => i += 1,
                    }
                }
            }
            [b'\'', b'\\', _, b'\'', ..] => i += 4,
            [b'\'', b'"', b'\'', ..] => i += 3,
            [b'"', ..] => {
                let hashes = bytes[..i].iter().rev().take_while(|b| **b == b'#').count();
                let raw = i > hashes && bytes[i - hashes - 1] == b'r';
                i += 1;
                while i < bytes.len() {
                    let b = bytes[i];
                    i += 1;
                    if b == b'"' && (!raw || bytes[i..].starts_with(&bytes[start - hashes..start]))
                    {
                        break;
                    }
                    if !raw && b == b'\\' && i < bytes.len() {
                        i += 1;
                    }
                }
            }
            _ => {
                i += 1;
                continue;
            }
        }
        for b in &mut out.get_or_insert_with(|| bytes.to_vec())[start..i] {
            if *b != b'\n' {
                *b = b' ';
            }
        }
    }
    out.map_or(std::borrow::Cow::Borrowed(text), |bytes| {
        std::borrow::Cow::Owned(String::from_utf8(bytes).expect("masked whole UTF-8 tokens"))
    })
}

fn gate(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    path.starts_with(".github/workflows/")
        || matches!(
            name,
            "AGENTS.md"
                | "Makefile"
                | "Justfile"
                | "Jenkinsfile"
                | ".gitlab-ci.yml"
                | "pyproject.toml"
                | "pytest.ini"
                | "tsconfig.json"
                | "clippy.toml"
                | ".clippy.toml"
                | "rustfmt.toml"
                | "codecov.yml"
        )
        || [
            "eslint",
            "jest.config",
            "vitest.config",
            "playwright.config",
            "coverage",
            "verify",
            "check.",
            "lint.",
            "test.sh",
            "test.ps1",
        ]
        .iter()
        .any(|s| name.contains(s))
            && !name.ends_with(".rs")
}

impl Inventory {
    pub(crate) fn collect(root: &Path, contract: &Contract) -> Result<Self> {
        let output = git_command()
            .current_dir(root)
            .args([
                "ls-files",
                "--cached",
                "--others",
                "--exclude-standard",
                "-z",
            ])
            .output()?;
        ensure!(output.status.success(), "Cannot inventory criteria");
        let mut inv = Self::default();
        let mut remaining = 128 * 1024 * 1024u64;
        for rel in std::str::from_utf8(&output.stdout)?
            .split('\0')
            .filter(|s| !s.is_empty())
        {
            ensure!(
                !rel.contains(['\\', ':']) && rel.split('/').all(|s| !matches!(s, "" | "." | "..")),
                "Unsafe inventory path"
            );
            let path = root.join(rel);
            let pinned = contract.protected_paths.iter().any(|s| s == rel)
                || contract.checks.iter().any(|c| {
                    c.argv.iter().any(|a| {
                        a.trim_start_matches("./") == rel
                            && matches!(
                                path.extension().and_then(|s| s.to_str()),
                                Some("sh" | "ps1" | "cmd" | "bat" | "py" | "js" | "mjs" | "ts")
                            )
                    })
                });
            let config = gate(rel);
            let source = matches!(
                path.extension().and_then(|s| s.to_str()),
                Some(
                    "rs" | "py"
                        | "go"
                        | "js"
                        | "jsx"
                        | "ts"
                        | "tsx"
                        | "mjs"
                        | "cjs"
                        | "java"
                        | "kt"
                        | "cs"
                        | "c"
                        | "cpp"
                        | "h"
                        | "sh"
                        | "ps1"
                        | "toml"
                        | "yaml"
                        | "yml"
                        | "json"
                        | "lean"
                )
            );
            if !source && !config && !pinned {
                continue;
            }
            if !parents_present(root, rel)? {
                continue;
            }
            let metadata = match path.symlink_metadata() {
                Ok(m) => m,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.into()),
            };
            ensure!(!crate::store::is_link(&path)?, "Unsafe criteria link");
            // ls-files still lists a deleted tracked file replaced by a directory.
            // Its old tests and protected digest must disappear from this inventory.
            if metadata.is_dir() {
                continue;
            }
            ensure!(
                metadata.is_file() && metadata.len() <= 4 * 1024 * 1024,
                "Unknown criteria coverage"
            );
            remaining = remaining
                .checked_sub(metadata.len())
                .context("Criteria inventory exceeds limit")?;
            let text = fs::read_to_string(&path)?;
            if pinned || config {
                // Indentation alone can disable a CI step or change a script's control flow.
                inv.pinned.insert(rel.into(), digest(text.as_bytes()));
            }
            if rel.ends_with("package.json") {
                let package: serde_json::Value = serde_json::from_str(&text)?;
                for key in ["scripts", "jest", "eslintConfig"] {
                    if let Some(value) = package.get(key) {
                        add(
                            &mut inv.gates,
                            digest(serde_json::to_string(&(rel, key, value))?.as_bytes()),
                        );
                    }
                }
            }
            let mut named = false;
            let declarations = if rel.ends_with(".rs") {
                rust_code(&text)
            } else {
                std::borrow::Cow::Borrowed(text.as_str())
            };
            for capture in TEST.captures_iter(&declarations) {
                if let Some(name) = capture.iter().skip(1).flatten().next() {
                    add(&mut inv.tests, digest(name.as_str().as_bytes()));
                    named = true;
                }
            }
            let name = path.file_name().unwrap().to_string_lossy();
            if !named
                && (name.starts_with("test_")
                    || name.contains(".test.")
                    || name.contains(".spec.")
                    || rel.starts_with("tests/")
                    || rel.contains("/tests/"))
            {
                add(&mut inv.tests, digest(text.as_bytes()));
            }
            for (index, source) in text.lines().enumerate() {
                let line = source.trim();
                if let Some(policy) = &contract.suppression_policy {
                    for (rule, pattern) in RULES.iter() {
                        if !policy.enforce.contains(rule) || !pattern.is_match(line) {
                            continue;
                        }
                        let hash = digest(source.as_bytes());
                        if !policy.exceptions.iter().any(|e| {
                            e.approved
                                && e.rule == *rule
                                && e.path == rel
                                && e.line as usize == index + 1
                                && e.sha256 == hash
                        }) {
                            add(
                                &mut inv.exceptions,
                                digest(format!("{rule:?}\0{rel}\0{hash}").as_bytes()),
                            );
                        }
                    }
                } else if RULES.iter().any(|(_, pattern)| pattern.is_match(line)) {
                    // Keep existing inventories comparable across restart.
                    add(&mut inv.exceptions, digest(line.as_bytes()));
                }
                if (rel.ends_with(".toml")
                    || rel.ends_with(".json")
                    || rel.ends_with(".yml")
                    || rel.ends_with(".yaml")
                    || rel.ends_with(".sh"))
                    && LIMIT.is_match(line)
                {
                    add(&mut inv.gates, digest(line.as_bytes()));
                }
            }
            if !contract.forbidden_imports.is_empty() {
                for capture in IMPORT.captures_iter(&text) {
                    let target = &capture[1];
                    if contract.forbidden_imports.iter().any(|s| {
                        target.strip_prefix(s.as_str()).is_some_and(|rest| {
                            rest.is_empty() || rest.starts_with(['/', '.', ':'])
                        })
                    }) {
                        add(
                            &mut inv.imports,
                            digest(format!("{rel}\0{target}").as_bytes()),
                        );
                    }
                }
            }
        }
        Ok(inv)
    }

    pub(crate) fn has_unapproved_suppressions(&self) -> bool {
        !self.exceptions.is_empty()
    }

    pub(crate) fn require_coverage(&self, c: &Contract) -> Result<()> {
        ensure!(
            c.protected_paths
                .iter()
                .all(|p| self.pinned.contains_key(p)),
            "Missing required criteria file"
        );
        Ok(())
    }

    pub(crate) fn compare(&self, current: &Self, c: &Contract, rev: &str) -> Change {
        if !contains(&self.imports, &current.imports) {
            return Change::Dependency;
        }
        if contains(&current.tests, &self.tests)
            && contains(&self.exceptions, &current.exceptions)
            && contains(&current.gates, &self.gates)
            && self.pinned == current.pinned
        {
            Change::Clean
        } else if c.replacement.as_ref().is_some_and(|r| r.revision == rev) {
            Change::Replacement
        } else {
            Change::Weakened
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_surviving_rust_test_does_not_cover_a_commented_one() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        crate::store::testing::init_repo(root)?;
        let contract = Contract::legacy(&[vec!["cargo".into(), "test".into()]]);
        let path = root.join("lib.rs");
        let kept = r#"#[test] fn kept() { let _ = ("/*", '"', '\"', b'\"', '\''); }
"#;
        let removed = "#[test] fn important() { /* nested */ }";
        fs::write(&path, format!("{kept}{removed}"))?;
        let before = Inventory::collect(root, &contract)?;
        for disabled in [
            format!("/* {removed} */"),
            format!("// {removed}"),
            format!("const TEXT:&str=r#\"{removed}\"#;"),
        ] {
            fs::write(&path, format!("{kept}{disabled}"))?;
            let after = Inventory::collect(root, &contract)?;
            assert_eq!(
                before.compare(&after, &contract, "candidate"),
                Change::Weakened
            );
        }
        Ok(())
    }

    #[test]
    fn project_exceptions_do_not_cover_other_sites_or_gates() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        crate::store::testing::init_repo(root)?;
        let source = "#[allow(dead_code)]";
        let mut contract = Contract::legacy(&[vec!["cargo".into(), "test".into()]]);
        contract.suppression_policy = Some(serde_json::from_value(serde_json::json!({
            "enforce":["lint","test_selection"],
            "exceptions":[{"rule":"lint","path":"a.rs","line":1,"sha256":digest(source.as_bytes()),
                "reason":"Externally called entry point","approved":true}]
        }))?);
        contract.validate()?;
        let before = Inventory::collect(root, &contract)?;
        let compare = || -> Result<Change> {
            Ok(before.compare(
                &Inventory::collect(root, &contract)?,
                &contract,
                "candidate",
            ))
        };
        fs::write(root.join("a.rs"), format!("{source}\n// example || true\n"))?;
        assert_eq!(compare()?, Change::Clean);
        for bad in [
            format!("{source}\n{source}"),
            format!("\n{source}"),
            "#[allow(warnings)]".into(),
            "#[ignore]".into(),
        ] {
            fs::write(root.join("a.rs"), bad)?;
            assert_eq!(compare()?, Change::Weakened);
        }
        fs::write(root.join("a.rs"), source)?;
        fs::write(root.join("other.rs"), source)?;
        assert_eq!(compare()?, Change::Weakened);
        contract.suppression_policy.as_mut().unwrap().exceptions[0].approved = false;
        assert!(contract.validate().is_err());
        let e = &mut contract.suppression_policy.as_mut().unwrap().exceptions[0];
        e.approved = true;
        e.reason.clear();
        assert!(contract.validate().is_err());
        Ok(())
    }

    #[test]
    fn compare_against_frozen_requirements_not_latest_worker_edit() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        crate::store::testing::init_repo(root)?;
        let mut c = Contract::legacy(&[vec!["cargo".into(), "test".into()]]);
        c.forbidden_imports.push("db".into());
        let test = "#[allow(dead_code)]\n#[test]\nfn add() {}\n";
        fs::write(root.join("a.rs"), test)?;
        fs::create_dir_all(root.join(".github/workflows"))?;
        fs::write(
            root.join(".github/workflows/ci.yml"),
            "jobs:\n  test:\n    run: cargo test\n",
        )?;
        fs::write(root.join("config.toml"), "coverage = 90\n")?;
        let before = Inventory::collect(root, &c)?;
        let compare = |contract: &Contract| -> Result<Change> {
            Ok(before.compare(&Inventory::collect(root, contract)?, contract, "candidate"))
        };
        fs::rename(root.join("a.rs"), root.join("b.rs"))?;
        assert_eq!(compare(&c)?, Change::Clean);
        for body in [
            "".into(),
            format!("#[ignore]\n{test}"),
            format!("{test}#[allow(warnings)]"),
            format!("#![allow(warnings)]\n{test}"),
            format!("{test}test.only('foo', () => 0);"),
        ] {
            fs::write(root.join("b.rs"), body)?;
            assert_eq!(compare(&c)?, Change::Weakened);
        }
        fs::write(root.join("b.rs"), format!("{test}use db::table;\n"))?;
        assert_eq!(compare(&c)?, Change::Dependency);
        fs::write(root.join("b.rs"), test)?;
        fs::write(root.join("config.toml"), "coverage = 70\n")?;
        assert_eq!(compare(&c)?, Change::Weakened);
        fs::write(root.join("config.toml"), "coverage = 90\n")?;
        fs::remove_file(root.join(".github/workflows/ci.yml"))?;
        assert_eq!(compare(&c)?, Change::Weakened);
        c.replacement = Some(crate::verification::Replacement {
            revision: "other".into(),
            reason: "new gate".into(),
            substitute: "check-1".into(),
        });
        assert_eq!(compare(&c)?, Change::Weakened);
        c.replacement.as_mut().unwrap().revision = "candidate".into();
        assert_eq!(compare(&c)?, Change::Replacement);
        Ok(())
    }
}
