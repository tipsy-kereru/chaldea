use links::{links, local_parts, LinkChecker};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

macro_rules! regex {
    ($pattern:literal) => {{
        static RE: std::sync::LazyLock<regex::Regex> =
            std::sync::LazyLock::new(|| regex::Regex::new($pattern).unwrap());
        &*RE
    }};
}

mod links;
mod lints;
mod skills;
#[cfg(test)]
mod tests;

type Result<T, E = String> = std::result::Result<T, E>;

const DELIVERABLES: [&str; 11] = [
    "README.md",
    "LICENSE",
    "docs/00-research.md",
    "docs/ROADMAP.md",
    "docs/install.md",
    "docs/workflow.md",
    "templates/AGENTS.md",
    "skills/catalog.json",
    "skills/respond/LICENSE",
    "install.sh",
    "docs/agent-guide.md",
];
const README_INDEX: [&str; 11] = [
    "AGENTS.md",
    "docs/agent-guide.md",
    "skills/catalog.json",
    "skills/run/SKILL.md",
    "skills/route/SKILL.md",
    "docs/workflow.md",
    "docs/install.md",
    "docs/DECISIONS.md",
    "docs/ROADMAP.md",
    "CHANGELOG.md",
    "templates/AGENTS.md",
];
const MANIFEST: &str = "scripts/source-manifest.json";

fn read_text(path: &Path) -> Result<String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    // Text-mode reads use universal newlines; skill budgets and seed digests use raw bytes.
    if text.contains('\r') {
        Ok(text.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Ok(text)
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    serde_json::from_str(&read_text(path)?).map_err(|e| format!("{}: {e}", path.display()))
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn check_deliverables(root: &Path, names: &[String], errors: &mut Vec<String>) {
    let mut check = |name: &str| {
        let path = root.join(name);
        if !path.is_file()
            || !read_text(&path).is_ok_and(|s| s.trim().chars().take(100).count() == 100)
        {
            errors.push(format!(
                "Missing deliverable or fewer than 100 characters: {name}"
            ));
        }
    };
    for name in DELIVERABLES {
        check(name);
    }
    for name in names {
        check(&format!("skills/{name}/SKILL.md"));
    }
    match read_text(&root.join("README.md")).and_then(|s| links(&s)) {
        Ok(targets) => {
            let indexed: HashSet<_> = targets
                .iter()
                .filter_map(|s| local_parts(s).map(|p| p.0))
                .collect();
            for name in README_INDEX {
                if !indexed.contains(name) {
                    errors.push(format!("README agent index is missing a link to {name}"));
                }
            }
        }
        Err(e) => errors.push(e),
    }
}

fn markdown(root: &Path, dir: &Path, docs: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            let name = entry.file_name();
            if matches!(
                name.to_str(),
                Some(".git" | ".agents" | ".chaldea-local" | "target")
            ) || (dir == root && matches!(name.to_str(), Some("references" | "temp")))
            {
                continue;
            }
            markdown(root, &path, docs)?;
        } else if path.extension().is_some_and(|ext| ext == "md") {
            docs.push(path);
        }
    }
    Ok(())
}

fn check_docs(root: &Path, checker: &mut LinkChecker, errors: &mut Vec<String>) -> usize {
    let mut docs = Vec::new();
    if let Err(e) = markdown(root, root, &mut docs) {
        errors.push(format!("Cannot enumerate package documentation: {e}"));
    }
    docs.sort();
    let mut count = 0;
    for path in docs {
        match checker.check(root, &path, None) {
            Ok(n) => count += n,
            Err(e) => errors.push(e),
        }
    }
    count
}

#[derive(Deserialize)]
struct Source {
    path: String,
    sha256: String,
    original_path: Option<String>,
}

#[derive(Deserialize)]
struct Manifest {
    seeded: Vec<Source>,
    local_sources: Option<Vec<Source>>,
}

fn check_hashes(root: &Path, entries: &[Source], label: &str, errors: &mut Vec<String>) {
    for entry in entries {
        let file = root.join(&entry.path);
        if !file.is_file() || !fs::read(file).is_ok_and(|raw| entry.sha256 == sha256(&raw)) {
            errors.push(format!("{label}: {}", entry.path));
        }
    }
}

fn check_originals(
    root: &Path,
    manifest: &Manifest,
    checker: &mut LinkChecker,
    errors: &mut Vec<String>,
) -> usize {
    let mut count = 0;
    for entry in &manifest.seeded {
        let Some(original) = entry.original_path.as_deref().filter(|s| !s.is_empty()) else {
            continue;
        };
        let path = Path::new(original);
        if !path.is_file() {
            errors.push(format!("Original source path unavailable: {original}"));
            continue;
        }
        let seed = root.join(&entry.path);
        match checker.check(root, &seed, path.parent()) {
            Ok(n) => count += n,
            Err(e) => errors.push(e),
        }
    }
    match &manifest.local_sources {
        Some(entries) => check_hashes(root, entries, "Local source missing or changed", errors),
        None => errors.push(format!("{MANIFEST}: missing local_sources array")),
    }
    count
}

fn check_commands(root: &Path, base: &str, errors: &mut Vec<String>) {
    let success = |program: &str, args: &[&str]| {
        Command::new(program)
            .args(args)
            .current_dir(root)
            .status()
            .is_ok_and(|s| s.success())
    };
    if !success("bash", &["-n", "install.sh"]) {
        errors.push("bash -n failed".into());
    }
    if !success("git", &["diff", "--check"]) {
        errors.push("git diff --check failed".into());
    }
    let revision = Command::new("git")
        .args([
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{base}^{{commit}}"),
        ])
        .current_dir(root)
        .output();
    match revision {
        Ok(out) if out.status.success() => {
            let hash = String::from_utf8_lossy(&out.stdout);
            if !success(
                "git",
                &["diff", &format!("{}..HEAD", hash.trim()), "--check", "--"],
            ) {
                errors.push(format!("git diff {base}..HEAD --check failed"));
            }
        }
        _ => errors.push(format!("Invalid baseline revision: {base}")),
    }
}

fn verify(root: &Path, base: &str, source_links: bool) -> ExitCode {
    let mut errors = Vec::new();
    let names = skills::catalog(root).unwrap_or_else(|e| {
        errors.push(e);
        vec![]
    });
    check_deliverables(root, &names, &mut errors);
    let manifest = match read_json::<Manifest>(&root.join(MANIFEST)) {
        Ok(manifest) => {
            check_hashes(root, &manifest.seeded, "Seeded source changed", &mut errors);
            Some(manifest)
        }
        Err(e) => {
            errors.push(e);
            None
        }
    };
    let mut checker = LinkChecker::default();
    let count = check_docs(root, &mut checker, &mut errors);
    if let Err(e) = skills::check(root, &names) {
        errors.push(e);
    }
    errors.extend(lints::meta_lints(root, &names));
    if let Err(e) = lints::formal_sync(root) {
        errors.push(e);
    }
    check_commands(root, base, &mut errors);
    let source_count = manifest
        .filter(|_| source_links)
        .map_or(0, |m| check_originals(root, &m, &mut checker, &mut errors));
    if !errors.is_empty() {
        for error in errors {
            println!("FAIL: {error}");
        }
        return ExitCode::FAILURE;
    }
    let skills = names.len();
    let required = DELIVERABLES.len() + skills;
    println!("PASS: {required} required deliverables (at least 100 characters), {count} package relative links, {skills} skill inventory/frontmatter/version/portable links, plugin manifests, D021 prose budgets, D022 formal-model diagram sync, Bash syntax, diff whitespace, seeded SHA-256");
    println!("User-supplied temp/ history is excluded from distribution-link checks; seeded references/ hashes remain mandatory.");
    if source_links {
        println!("PASS: {source_count} links relative to original seeded locations; nine recorded local-source hashes match");
    } else {
        println!("Original seeded-source links require the separate --source-links check (D001).");
    }
    ExitCode::SUCCESS
}

// Keep archive inputs independent of untracked files and refuse redirects before copying.
fn package_files(root: &Path) -> Result<Vec<String>> {
    let regular = |relative: &str| -> Result<()> {
        let mut path = root.to_owned();
        for part in relative.split('/') {
            path.push(part);
            let meta =
                fs::symlink_metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    return Err(format!("Redirected archive input: {relative}"));
                }
            }
            if meta.is_symlink() {
                return Err(format!("Redirected archive input: {relative}"));
            }
        }
        if !path.is_file() {
            return Err(format!("Not a regular archive input: {relative}"));
        }
        Ok(())
    };
    let catalog = "skills/catalog.json";
    regular(catalog)?;
    let mut paths = vec![catalog.to_owned()];
    for path in [
        "VERSION",
        "LICENSE",
        "install.sh",
        lints::TEMPLATE,
        "skills/respond/LICENSE",
    ] {
        regular(path)?;
        paths.push(path.to_owned());
    }
    for name in skills::catalog(root)? {
        let path = format!("skills/{name}/SKILL.md");
        regular(&path)?;
        paths.push(path);
    }
    Ok(paths)
}

const USAGE: &str = "usage: chaldea-verify [-h] [--source-links] [--base BASE] | --package-files";

fn usage_error(message: &str) -> ExitCode {
    eprintln!("{USAGE}\nchaldea-verify: error: {message}");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let mut base = String::from("d5538a3");
    let mut source_links = false;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--package-files" if env::args().len() == 2 => {
                return match package_files(Path::new(".")) {
                    Ok(files) => {
                        println!("{}", files.join("\n"));
                        ExitCode::SUCCESS
                    }
                    Err(error) => {
                        eprintln!("{error}");
                        ExitCode::FAILURE
                    }
                };
            }
            "-h" | "--help" => {
                println!("{USAGE}\n\nVerify Chaldea package, links, and seeded-source preservation.\n\noptions:\n  -h, --help      show this help message and exit\n  --source-links  Also check seeded links against their original source locations\n  --base BASE     Committed whitespace-check baseline revision (default: d5538a3)\n  --package-files List validated portable archive inputs instead of verifying the repository");
                return ExitCode::SUCCESS;
            }
            "--source-links" => source_links = true,
            "--base" => match args.next() {
                Some(value) if !value.starts_with('-') || value == "-" => base = value,
                _ => return usage_error("argument --base: expected one argument"),
            },
            _ if arg.starts_with("--base=") => base = arg[7..].to_owned(),
            _ => return usage_error(&format!("unrecognized arguments: {arg}")),
        }
    }
    match env::current_dir() {
        Ok(root) => verify(&root, &base, source_links),
        Err(e) => {
            println!("FAIL: {e}");
            ExitCode::FAILURE
        }
    }
}
