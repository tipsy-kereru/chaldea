//! Structured locations, never free-form reviewer or worker text.
use crate::models::TaskRecord;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    id: String,
    category: String,
    path: String,
    line: u32,
}

impl Finding {
    pub(crate) fn valid(&self) -> bool {
        self.id.strip_prefix('F').is_some_and(|n| {
            n.len() <= 3
                && !n.starts_with('0')
                && n.bytes().all(|b| b.is_ascii_digit())
                && !n.is_empty()
        }) && matches!(
            self.category.as_str(),
            "correctness" | "security" | "tests" | "scope" | "performance" | "docs"
        ) && safe_location(&self.path, self.line)
    }

    pub(crate) fn regular_file(&self, root: &std::path::Path) -> bool {
        regular_file(root, &self.path)
    }

    pub(crate) fn in_scope(&self, task: &TaskRecord) -> bool {
        self.valid() && in_scope(task, &self.path)
    }
}

fn safe_location(path: &str, line: u32) -> bool {
    line > 0
        && path.len() <= 240
        && path.split('/').all(|part| {
            !part.is_empty()
                && !part.ends_with('.')
                && !part.eq_ignore_ascii_case(".git")
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
}

fn regular_file(root: &std::path::Path, relative: &str) -> bool {
    let path = root.join(relative);
    matches!(crate::disk_gate::parents_present(root, relative), Ok(true))
        && path.symlink_metadata().is_ok_and(|m| m.is_file())
        && matches!(crate::store::is_link(&path), Ok(false))
}

fn in_scope(task: &TaskRecord, path: &str) -> bool {
    task.allowed_paths
        .iter()
        .any(|p| crate::disk_gate::matches_allowed(path, p))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Diagnostic {
    path: String,
    line: u32,
    rule: Option<String>,
}

impl Diagnostic {
    pub(crate) fn allowed(&self, task: &TaskRecord, root: &std::path::Path) -> bool {
        safe_location(&self.path, self.line)
            && in_scope(task, &self.path)
            && self.rule.as_deref().is_none_or(valid_code)
            && regular_file(root, &self.path)
    }
}

fn valid_code(s: &str) -> bool {
    s.strip_prefix('E')
        .or_else(|| s.strip_prefix("TS"))
        .is_some_and(|n| n.len() == 4 && n.bytes().all(|b| b.is_ascii_digit()))
}

pub(crate) fn diagnostic(
    task: &TaskRecord,
    root: &std::path::Path,
    stderr: &str,
    stdout: &str,
) -> Option<Diagnostic> {
    static LOCATION: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
        r"^(?:--> )?([a-zA-Z0-9_./\\-]{1,240})(?::([0-9]{1,9}):[0-9]+(?:[: ]|$)|\(([0-9]{1,9}),[0-9]+\): error (TS[0-9]{4}):)"
    ).unwrap()
    });
    let mut rule = None;
    for s in stderr
        .lines()
        .chain(stdout.lines())
        .take(2048)
        .map(str::trim)
    {
        if let Some(error) = s.strip_prefix("error[") {
            rule = error
                .split_once("]:")
                .map(|(code, _)| code)
                .filter(|s| valid_code(s));
            continue;
        }
        let Some(m) = LOCATION.captures(s) else {
            continue;
        };
        let location = Diagnostic {
            path: m[1].replace('\\', "/"),
            line: m.get(2).or_else(|| m.get(3))?.as_str().parse().ok()?,
            rule: m.get(4).map(|x| x.as_str()).or(rule).map(str::to_owned),
        };
        if location.allowed(task, root) {
            return Some(location);
        }
    }
    None
}

pub(crate) const BREAKS: [char; 10] = [
    '\n', '\r', '\x0b', '\x0c', '\x1c', '\x1d', '\x1e', '\u{85}', '\u{2028}', '\u{2029}',
];

pub(crate) fn parse(text: &str) -> Vec<Finding> {
    let mut findings = Vec::new();
    // The caller validated the final verdict. Ignore examples quoted earlier in the review.
    let mut rest = text.trim_end_matches(|c: char| c.is_whitespace() || BREAKS.contains(&c));
    while let Some((prefix, _)) = rest.rsplit_once(BREAKS) {
        rest = if rest.as_bytes()[prefix.len()] == b'\n' {
            prefix.strip_suffix('\r').unwrap_or(prefix)
        } else {
            prefix
        };
        let line = rest.rsplit(BREAKS).next().unwrap_or_default();
        if !line.starts_with("FINDING ") || line.len() > 300 {
            break;
        }
        let mut fields = line[8..].split_ascii_whitespace();
        let (Some(id), Some(category), Some(location), None) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let Some((path, line)) = location.rsplit_once(':') else {
            continue;
        };
        let Ok(line) = line.parse() else { continue };
        let f = Finding {
            id: id.into(),
            category: category.into(),
            path: path.into(),
            line,
        };
        if f.valid() && !findings.iter().any(|old: &Finding| old.id == id) {
            findings.push(f);
            if findings.len() == 12 {
                break;
            }
        }
    }
    findings.reverse();
    findings
}

#[test]
fn amendments_reject_redirected_ancestors() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().canonicalize()?;
    std::fs::create_dir(root.join("real"))?;
    std::fs::write(root.join("real/a"), "a")?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("real"), root.join("alias"))?;
    #[cfg(windows)]
    assert!(std::process::Command::new("cmd.exe")
        .current_dir(&root)
        .args(["/D", "/C", "mklink", "/J", "alias", "real"])
        .output()?
        .status
        .success());
    let findings =
        parse("FINDING F1 tests alias/a:1\nFINDING F2 tests real/a:1\nVERDICT: REQUEST CHANGES");
    assert!(!findings[0].regular_file(&root));
    assert!(findings[1].regular_file(&root));
    Ok(())
}
#[test]
fn ignores_free_text_duplicates_and_unsafe_locations() {
    let lines = "FINDING F1 tests old.rs:1\nquoted example above\nFINDING F1 tests src/main.rs:9\nFINDING F2 security ../outside:3\nFINDING F3 scope a:0\nFINDING F4 docs a:1 secret\nFINDING F5 docs C:/secret:1\nVERDICT: REQUEST CHANGES";
    assert_eq!(parse(lines).len(), 1);
    assert_eq!(parse(lines)[0].line, 9);
    for sep in BREAKS {
        assert_eq!(parse(&format!("{lines}{sep} \n")), parse(lines));
    }
    for sep in ["\r", "\n", "\r\n", "\u{2028}"] {
        assert!(parse(&format!(
            "FINDING F1 tests old.rs:9\nexample only{sep}VERDICT: REQUEST CHANGES"
        ))
        .is_empty());
        assert_eq!(
            parse(&format!(
                "FINDING F1 tests real.rs:3{sep}VERDICT: REQUEST CHANGES"
            ))[0]
                .line,
            3
        );
    }
}
