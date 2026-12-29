//! Exercise the read-only trunk checks against disposable repositories.
use anyhow::{ensure, Context, Result};
use chaldea_runtime::disk_gate::{git_command, snapshot_worktree, tree_id};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const BRANCH: &str = "feat/node";

struct Fixture {
    _temp: tempfile::TempDir,
    home: PathBuf,
    repo: PathBuf,
    tree: PathBuf,
    nodes: PathBuf,
    base: String,
}

fn fixture_git(dir: &Path, args: &[&str]) -> Command {
    let mut command = git_command();
    command
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", dir.join("no-global"))
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.org",
            "-c",
            "core.autocrlf=false",
            // Detached maintenance outlives its command and removes its lock during a snapshot.
            "-c",
            "maintenance.auto=false",
        ])
        .args(args);
    command
}

fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let out = fixture_git(dir, args).output()?;
    ensure!(out.status.success(), "git {args:?}: {out:?}");
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}

fn write(dir: &Path, rel: &str, content: &str) -> Result<()> {
    let path = dir.join(rel);
    fs::create_dir_all(path.parent().context("no parent")?)?;
    Ok(fs::write(path, content)?)
}

fn commit(dir: &Path, files: &[(&str, &str)]) -> Result<String> {
    for (rel, content) in files {
        write(dir, rel, content)?;
    }
    git(dir, &["add", "-A"])?;
    git(dir, &["commit", "--allow-empty", "-m", "change"])?;
    git(dir, &["rev-parse", "HEAD"])
}

fn link_dir(link: &Path, target: &Path) -> Result<()> {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link)?;
    #[cfg(windows)]
    {
        let out = Command::new("cmd")
            .args(["/D", "/C", "mklink", "/J"])
            .args([link, target])
            .output()?;
        ensure!(out.status.success(), "{out:?}");
    }
    Ok(())
}

fn node(extra: Value) -> Value {
    let mut node = json!({"id": "N1", "branch": BRANCH, "allowed_paths": ["src/chat/"],
        "contract_paths": ["src/api/types.rs"], "carry_review": true,
        "security_review": false, "expires": "2999-01-01T00:00:00Z"});
    for (key, value) in extra.as_object().into_iter().flatten() {
        node[key] = value.clone();
    }
    node
}

fn list(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .map(|v| v.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

impl Fixture {
    fn new() -> Result<Self> {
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
        fs::create_dir(&repo)?;
        fs::create_dir(home.join("host"))?;
        fs::create_dir(home.join("worktrees"))?;
        git(&repo, &["init", "--template=", "-b", "main"])?;
        git(&repo, &["config", "core.autocrlf", "false"])?;
        let base = commit(
            &repo,
            &[
                (".gitignore", ".env\n/target\n"),
                ("src/chat/a.py", "if x:\n    one()\n    two()\n"),
                ("src/api/types.rs", "struct A;\n"),
                ("docs/guide.txt", "guide\n"),
                ("Cargo.lock", "version = 3\n"),
            ],
        )?;
        let tree = home.join("worktrees").join("node");
        let path = tree.to_str().context("non-UTF8 path")?.to_owned();
        git(&repo, &["worktree", "add", "-b", BRANCH, &path])?;
        let fixture = Self {
            nodes: home.join("host/nodes.json"),
            _temp: temp,
            home,
            repo,
            tree,
            base,
        };
        fixture.set_nodes(&[node(json!({}))])?;
        Ok(fixture)
    }

    fn set_nodes(&self, nodes: &[Value]) -> Result<()> {
        let file = json!({"version": 1, "trunk": "main", "nodes": nodes});
        Ok(fs::write(&self.nodes, file.to_string())?)
    }

    fn run(&self, code: i32, args: &[&str]) -> Result<Value> {
        let run = |json: bool| {
            Command::new(env!("CARGO_BIN_EXE_chaldea-runtime"))
                .current_dir(&self.home)
                .arg("trunk")
                .args(args)
                .args(json.then_some("--json"))
                .output()
        };
        let out = run(true)?;
        ensure!(out.status.code() == Some(code), "{args:?}: {out:?}");
        let report: Value = serde_json::from_slice(&out.stdout)?;
        let status = ["PASS", "FAIL", "BLOCKED", "CONDITIONAL"][code as usize];
        assert_eq!(report["status"], status);
        assert_eq!(report["exit_code"], code);
        assert_eq!(report["command"], args[0]);
        assert!(report["reasons"].is_array());
        let grants = "grants no merge or deletion authority";
        assert!(report["authority"]
            .as_str()
            .is_some_and(|s| s.contains(grants)));
        let plain = run(false)?;
        let line = String::from_utf8(plain.stdout)?;
        assert_eq!(plain.status.code(), Some(code));
        assert_eq!(line.lines().count(), 1, "{line}");
        assert!(line.contains(status) && line.contains(grants), "{line}");
        Ok(report)
    }

    fn check(&self, code: i32, reviewed: &str, candidate: Option<&str>) -> Result<Value> {
        let (repo, nodes) = (self.repo.to_str().unwrap(), self.nodes.to_str().unwrap());
        let mut args = vec![
            "check",
            "--repo",
            repo,
            "--nodes",
            nodes,
            "--node",
            "N1",
            "--base",
            &self.base,
            "--reviewed",
            reviewed,
        ];
        if let Some(sha) = candidate {
            args.extend(["--candidate", sha]);
        }
        self.run(code, &args)
    }

    fn hygiene(&self, code: i32, extra: &[&str]) -> Result<Value> {
        let (repo, nodes) = (self.repo.to_str().unwrap(), self.nodes.to_str().unwrap());
        let mut args = vec!["hygiene", "--repo", repo, "--nodes", nodes];
        args.extend(extra);
        self.run(code, &args)
    }

    fn cleanup(&self, code: i32, tree: &Path, head: &str, extra: &[&str]) -> Result<Value> {
        let (repo, tree) = (self.repo.to_str().unwrap(), tree.to_str().unwrap());
        let mut args = vec![
            "cleanup",
            "--repo",
            repo,
            "--worktree",
            tree,
            "--head",
            head,
        ];
        args.extend(extra);
        self.run(code, &args)
    }

    fn review(&self) -> Result<String> {
        commit(&self.tree, &[("src/chat/b.py", "new\n")])
    }

    fn rebase(&self) -> Result<String> {
        git(&self.tree, &["rebase", "main"])?;
        git(&self.tree, &["rev-parse", "HEAD"])
    }

    /// Every file below the fixture, including the shared Git directory and indexes.
    fn contents(&self) -> Result<Vec<(PathBuf, Vec<u8>)>> {
        let mut files = Vec::new();
        let mut pending = vec![self.home.clone()];
        while let Some(dir) = pending.pop() {
            for entry in fs::read_dir(dir)? {
                let path = entry?.path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    files.push((path.clone(), fs::read(path)?));
                }
            }
        }
        files.sort();
        Ok(files)
    }

    fn assert_unchanged(&self, before: &[(PathBuf, Vec<u8>)], message: &str) -> Result<()> {
        let after = self.contents()?;
        let only = |a: &[(PathBuf, Vec<u8>)], b: &[(PathBuf, Vec<u8>)]| -> Vec<PathBuf> {
            let differs = a.iter().filter(|file| !b.contains(file));
            differs.map(|(path, _)| path.clone()).collect()
        };
        // A path in both lists changed its bytes.
        assert!(
            before == after,
            "{message}; removed or changed: {:?}; added or changed: {:?}",
            only(before, &after),
            only(&after, before)
        );
        Ok(())
    }
}

#[test]
fn fixture_git_starts_no_background_maintenance() -> Result<()> {
    let f = Fixture::new()?;
    f.review()?;
    let trace = f.home.join("trace");
    let out = fixture_git(&f.repo, &["merge", "--ff-only", BRANCH])
        .env("GIT_TRACE", &trace)
        .output()?;
    ensure!(out.status.success(), "{out:?}");
    let trace = fs::read_to_string(trace)?;
    assert!(trace.contains("merge"), "{trace}");
    assert!(!trace.contains("maintenance run"), "{trace}");
    Ok(())
}

#[test]
fn unchanged_trunk_is_case_a() -> Result<()> {
    let f = Fixture::new()?;
    let reviewed = f.review()?;
    let report = f.check(0, &reviewed, None)?;
    assert_eq!(report["case"], "A");
    assert_eq!(report["reasons"], json!([]));
    f.check(0, &reviewed, Some(&reviewed))?;

    write(&f.tree, "src/chat/b.py", "dirty\n")?;
    assert_eq!(f.check(2, &reviewed, None)?["case"], "BLOCKED");
    Ok(())
}

#[test]
fn eligible_rebase_is_case_b_and_writes_nothing() -> Result<()> {
    let f = Fixture::new()?;
    let reviewed = f.review()?;
    commit(&f.repo, &[("docs/guide.txt", "updated\n")])?;
    let predicted = f.check(1, &reviewed, None)?;
    assert_eq!(predicted["prediction"], true);
    assert_eq!(predicted["delta_equal"], Value::Null);
    assert_eq!(predicted["case_b_eligible"], false);
    assert_eq!(predicted["rebase_predicted_eligible"], true);
    assert_eq!(predicted["reasons"], json!(["candidate_required"]));

    let head = f.rebase()?;
    // A stale index stat would make an ordinary status refresh the index.
    let same = fs::read(f.tree.join("src/chat/a.py"))?;
    fs::write(f.tree.join("src/chat/a.py"), same)?;
    let before = f.contents()?;
    let report = f.check(3, &reviewed, Some(&head))?;
    f.hygiene(0, &["--sizes"])?;
    f.assert_unchanged(&before, "a read-only check changed a file")?;
    assert_eq!(report["case"], "B");
    assert_eq!(report["next"], "rerun_required_dod");
    assert_eq!(report["case_b_eligible"], true);
    assert_eq!(report["prediction"], false);
    assert_eq!(report["rebase_predicted_eligible"], false);
    assert_eq!(report["delta_equal"], true);
    assert_eq!(report["patch_id_verbatim_equal"], true);
    assert_eq!(report["reasons"], json!([]));

    // The branch must point to the revision under judgment.
    f.check(2, &reviewed, None)?;
    for extra in [
        json!({"carry_review": false}),
        json!({"security_review": true}),
        json!({"security_review": null}),
    ] {
        f.set_nodes(&[node(extra)])?;
        let report = f.check(1, &reviewed, Some(&head))?;
        assert_eq!(report["case"], "C");
        assert_eq!(report["case_b_eligible"], false);
    }
    // Leaving the opt-in out is the same as declining it.
    let mut silent = node(json!({}));
    silent.as_object_mut().unwrap().remove("carry_review");
    f.set_nodes(&[silent])?;
    let report = f.check(1, &reviewed, Some(&head))?;
    assert_eq!(report["reasons"], json!(["carry_review_not_enabled"]));
    Ok(())
}

#[test]
fn indentation_only_change_is_detected() -> Result<()> {
    let f = Fixture::new()?;
    let reviewed = commit(
        &f.tree,
        &[(
            "src/chat/a.py",
            "if x:\n    one()\n    two()\n    three()\n",
        )],
    )?;
    commit(&f.repo, &[("docs/guide.txt", "updated\n")])?;
    f.rebase()?;
    write(
        &f.tree,
        "src/chat/a.py",
        "if x:\n    one()\n    two()\nthree()\n",
    )?;
    git(&f.tree, &["commit", "-a", "--amend", "--no-edit"])?;
    let head = git(&f.tree, &["rev-parse", "HEAD"])?;
    let report = f.check(1, &reviewed, Some(&head))?;
    assert_eq!(report["delta_equal"], false);
    assert_eq!(report["patch_id_verbatim_equal"], false);
    assert_eq!(report["reasons"], json!(["delta_changed"]));
    Ok(())
}

#[test]
fn mode_only_change_is_detected() -> Result<()> {
    let f = Fixture::new()?;
    let reviewed = f.review()?;
    commit(&f.repo, &[("docs/guide.txt", "updated\n")])?;
    f.rebase()?;
    git(&f.tree, &["config", "core.fileMode", "false"])?;
    git(&f.tree, &["update-index", "--chmod=+x", "src/chat/b.py"])?;
    git(&f.tree, &["commit", "--amend", "--no-edit"])?;
    let head = git(&f.tree, &["rev-parse", "HEAD"])?;
    let report = f.check(1, &reviewed, Some(&head))?;
    assert_eq!(report["delta_equal"], false);
    assert_eq!(report["reasons"], json!(["delta_changed"]));
    Ok(())
}

#[test]
fn renamed_contract_file_overlaps() -> Result<()> {
    let f = Fixture::new()?;
    let reviewed = f.review()?;
    git(&f.repo, &["config", "diff.renames", "copies"])?;
    git(&f.repo, &["mv", "src/api/types.rs", "docs/types.rs"])?;
    commit(&f.repo, &[])?;
    let head = f.rebase()?;
    let report = f.check(1, &reviewed, Some(&head))?;
    assert_eq!(report["overlap"], json!(["src/api/types.rs"]));
    assert_eq!(report["reasons"], json!(["trunk_overlaps_node"]));

    // Moving a file out of the node's own folder is outside its scope too.
    let f = Fixture::new()?;
    git(&f.tree, &["mv", "src/chat/a.py", "docs/a.py"])?;
    let reviewed = commit(&f.tree, &[])?;
    commit(&f.repo, &[("docs/guide.txt", "updated\n")])?;
    let report = f.check(1, &reviewed, None)?;
    assert_eq!(report["outside_allowed"], json!(["docs/a.py"]));
    Ok(())
}

#[test]
fn shared_paths_always_need_review() -> Result<()> {
    for path in [
        "Cargo.lock",
        ".github/workflows/ci.yml",
        "AGENTS.md",
        "web/package.json",
        ".gitattributes",
        "skills/x/SKILL.md",
        ".chaldea-settings.json",
        ".chaldea/state.md",
        ".gemini/settings.json",
        ".clippy.toml",
    ] {
        let f = Fixture::new()?;
        let reviewed = f.review()?;
        commit(&f.repo, &[(path, "changed\n")])?;
        let report = f.check(1, &reviewed, None)?;
        assert_eq!(report["shared"], json!([path]));
        assert_eq!(
            report["reasons"],
            json!(["shared_path_changed", "candidate_required"])
        );
        assert_eq!(report["rebase_predicted_eligible"], false);
    }
    // The node's own side counts too, and a project can add paths.
    let f = Fixture::new()?;
    let reviewed = commit(&f.tree, &[("src/chat/Cargo.toml", "[package]\n")])?;
    commit(&f.repo, &[("db/schema.sql", "create\n")])?;
    let mut file: Value = serde_json::from_slice(&fs::read(&f.nodes)?)?;
    file["shared_paths"] = json!(["DB/"]);
    fs::write(&f.nodes, file.to_string())?;
    assert_eq!(
        f.check(1, &reviewed, None)?["shared"],
        json!(["db/schema.sql", "src/chat/Cargo.toml"])
    );
    Ok(())
}

#[test]
fn case_differences_still_overlap() -> Result<()> {
    let f = Fixture::new()?;
    let reviewed = f.review()?;
    // Build the tree directly: a case-insensitive disk would merge the two folders.
    let blob = git(&f.repo, &["rev-parse", "HEAD:docs/guide.txt"])?;
    let entry = format!("100644,{blob},SRC/Chat/other.py");
    git(&f.repo, &["update-index", "--add", "--cacheinfo", &entry])?;
    git(&f.repo, &["commit", "-m", "case"])?;
    git(&f.repo, &["reset", "--hard"])?;
    let report = f.check(1, &reviewed, None)?;
    assert_eq!(report["overlap"], json!(["SRC/Chat/other.py"]));
    Ok(())
}

#[test]
fn repeated_rebases_compare_with_the_reviewed_pair() -> Result<()> {
    let f = Fixture::new()?;
    let reviewed = f.review()?;
    let mut head = String::new();
    for text in ["one\n", "two\n"] {
        commit(&f.repo, &[("docs/guide.txt", text)])?;
        head = f.rebase()?;
        let report = f.check(3, &reviewed, Some(&head))?;
        assert_eq!(report["case"], "B");
        assert_eq!(report["base"], f.base);
    }
    // A change slipped into one rebase stays visible after the next clean one.
    write(&f.tree, "src/chat/b.py", "drift\n")?;
    git(&f.tree, &["commit", "-a", "--amend", "--no-edit"])?;
    let drifted = git(&f.tree, &["rev-parse", "HEAD"])?;
    assert_ne!(drifted, head);
    commit(&f.repo, &[("docs/guide.txt", "three\n")])?;
    let head = f.rebase()?;
    let report = f.check(1, &reviewed, Some(&head))?;
    assert_eq!(report["reasons"], json!(["delta_changed"]));
    Ok(())
}

#[test]
fn merge_commit_and_unrebased_candidate_are_rejected() -> Result<()> {
    let f = Fixture::new()?;
    let reviewed = f.review()?;
    commit(&f.repo, &[("docs/guide.txt", "updated\n")])?;
    let report = f.check(1, &reviewed, Some(&reviewed))?;
    assert!(list(&report["reasons"]).contains(&"candidate_not_on_trunk"));
    git(&f.tree, &["merge", "--no-edit", "main"])?;
    let head = git(&f.tree, &["rev-parse", "HEAD"])?;
    let report = f.check(1, &reviewed, Some(&head))?;
    assert_eq!(report["delta_equal"], true);
    assert_eq!(report["reasons"], json!(["candidate_contains_merge"]));
    Ok(())
}

#[test]
fn rewritten_trunk_and_bad_identities_are_blocked() -> Result<()> {
    let f = Fixture::new()?;
    let reviewed = f.review()?;
    for bad in ["HEAD", BRANCH, &reviewed[..12], &"0".repeat(40)] {
        f.check(2, bad, None)?;
    }
    git(&f.repo, &["commit", "--amend", "-m", "rewritten"])?;
    let report = f.check(2, &reviewed, None)?;
    assert_eq!(report["case"], "BLOCKED");
    assert!(list(&report["reasons"])[0].contains("not an ancestor of trunk"));
    // A local replacement must not hide the rewrite.
    let trunk = git(&f.repo, &["rev-parse", "HEAD"])?;
    git(&f.repo, &["replace", &trunk, &f.base])?;
    f.check(2, &reviewed, None)?;
    Ok(())
}

#[test]
fn node_file_must_be_external_and_valid() -> Result<()> {
    let mut f = Fixture::new()?;
    let good = fs::read(&f.nodes)?;
    let external = f.nodes.clone();
    let reviewed = f.review()?;
    let exclude = f.repo.join(".git/info");
    fs::create_dir_all(&exclude)?;
    fs::write(exclude.join("exclude"), "nodes.json\n")?;
    for inside in [
        f.repo.join("nodes.json"),
        f.tree.join("nodes.json"),
        f.repo.join(".git/nodes.json"),
    ] {
        fs::write(&inside, &good)?;
        f.nodes = inside.clone();
        f.check(2, &reviewed, None)?;
        f.hygiene(2, &[])?;
        if !inside.starts_with(f.repo.join(".git")) {
            f.run(2, &["overlap", "--nodes", inside.to_str().unwrap()])?;
        }
        fs::remove_file(inside)?;
    }
    link_dir(&f.home.join("alias"), &f.home.join("host"))?;
    f.nodes = f.home.join("alias/nodes.json");
    f.check(2, &reviewed, None)?;
    f.run(2, &["overlap", "--nodes", "host/nodes.json"])?;

    f.nodes = external;
    f.check(0, &reviewed, None)?;
    for bad in [
        json!({"id": "OTHER"}),
        json!({"branch": "--all"}),
        json!({"branch": "main"}),
        json!({"branch": "refs/heads/main"}),
        json!({"allowed_paths": ["../up"]}),
        json!({"allowed_paths": []}),
        json!({"expires": "tomorrow"}),
        json!({"unknown": 1}),
    ] {
        f.set_nodes(&[node(bad)])?;
        f.check(2, &reviewed, None)?;
    }
    fs::write(&f.nodes, "{")?;
    f.hygiene(2, &[])?;
    Ok(())
}

#[test]
fn overlap_compares_fixed_prefixes() -> Result<()> {
    let f = Fixture::new()?;
    let nodes = f.nodes.to_str().unwrap();
    let args = ["overlap", "--nodes", nodes];
    f.run(0, &args)?;
    let other = |paths: Value, contracts: Value| {
        node(
            json!({"id": "N2", "branch": "feat/two", "allowed_paths": paths,
            "contract_paths": contracts}),
        )
    };
    for (paths, contracts, code) in [
        (json!(["src/chatter/"]), json!([]), 0),
        (json!(["src/chat/deep/x.py"]), json!([]), 1),
        (json!(["SRC/Chat"]), json!([]), 1),
        (json!(["src/*.rs"]), json!([]), 1),
        (json!(["**/x.rs"]), json!([]), 1),
        (json!(["src/api/types.rs"]), json!([]), 1),
        (json!(["docs/"]), json!(["src/chat/a.py"]), 1),
        (json!(["docs/"]), json!(["src/api/types.rs"]), 0),
    ] {
        f.set_nodes(&[node(json!({})), other(paths, contracts)])?;
        let report = f.run(code, &args)?;
        assert_eq!(report["overlap"].as_array().unwrap().is_empty(), code == 0);
    }
    Ok(())
}

#[test]
fn hygiene_reports_without_calling_anything_deletable() -> Result<()> {
    let f = Fixture::new()?;
    write(&f.tree, "src/chat/wip.py", "unfinished\n")?;
    commit(&f.repo, &[("docs/guide.txt", "updated\n")])?;
    let report = f.hygiene(0, &["--sizes"])?;
    let row = &report["worktrees"][1];
    assert_eq!(row["state"], "merged_or_unstarted");
    assert_eq!(row["unique_commits"], 0);
    assert_eq!(row["behind"], 1);
    assert_eq!(row["dirty"], 1);
    assert!(row["size_bytes"].as_u64().is_some_and(|n| n > 0));
    assert!(!report.to_string().contains("deletable"));

    // Break every placement rule at once.
    f.set_nodes(&[node(json!({"expires": "2020-01-01T00:00:00Z"}))])?;
    write(&f.repo, "docs/guide.txt", "dirty\n")?;
    fs::create_dir(f.home.join("worktrees/leftover"))?;
    let stray = f.home.join("stray");
    git(
        &f.repo,
        &[
            "worktree",
            "add",
            "-b",
            "feat/unknown",
            stray.to_str().unwrap(),
        ],
    )?;
    let gone = f.home.join("worktrees/gone");
    git(
        &f.repo,
        &["worktree", "add", "--detach", gone.to_str().unwrap()],
    )?;
    fs::remove_dir_all(&gone)?;
    let report = f.hygiene(1, &[])?;
    assert_eq!(
        report["reasons"],
        json!([
            "detached_head",
            "expired",
            "folder_registration_mismatch",
            "main_checkout_dirty",
            "outside_worktrees_folder",
            "unlisted_worktree_branch",
            "unregistered_entry"
        ])
    );
    Ok(())
}

#[test]
fn cleanup_only_inspects() -> Result<()> {
    let f = Fixture::new()?;
    let head = f.review()?;
    let report = f.cleanup(1, &f.tree, &head, &[])?;
    assert_eq!(report["reasons"], json!(["head_not_in_trunk"]));
    git(&f.repo, &["merge", "--ff-only", BRANCH])?;

    write(&f.tree, ".env", "TOKEN=example\n")?;
    write(&f.tree, "target/out.bin", "x")?;
    let external = f.home.join("target-b");
    fs::create_dir(&external)?;
    let before = f.contents()?;
    let args = ["--target-dir", external.to_str().unwrap()];
    let report = f.cleanup(3, &f.tree, &head, &args)?;
    f.assert_unchanged(&before, "cleanup changed a file")?;
    assert_eq!(report["ignored_to_review"], json!([".env"]));
    assert_eq!(report["ignored_build_output"], json!(["target/"]));
    assert_eq!(report["target_dirs"][0]["inside_worktree"], false);
    let manual = list(&report["manual"]);
    assert!(manual.contains(&"decide_ignored_file_preservation"));
    assert!(manual.contains(&"handle_external_build_output"));
    assert!(manual.contains(&"confirm_review_pass_and_user_approval"));

    // Never accept output folders that hold a checkout.
    for target in [&f.repo, &f.home, &f.home.join("worktrees")] {
        let args = ["--target-dir", target.to_str().unwrap()];
        let report = f.cleanup(1, &f.tree, &head, &args)?;
        assert_eq!(report["reasons"], json!(["unsafe_target_dir"]));
    }
    let (a, b) = (f.repo.to_str().unwrap(), f.home.to_str().unwrap());
    let report = f.cleanup(1, &f.tree, &head, &["--target-dir", a, "--target-dir", b])?;
    assert_eq!(report["reasons"], json!(["unsafe_target_dir"]));

    // An index flag can hide an edit from Git status.
    git(
        &f.tree,
        &["update-index", "--assume-unchanged", "docs/guide.txt"],
    )?;
    write(&f.tree, "docs/guide.txt", "hidden edit\n")?;
    let report = f.cleanup(3, &f.tree, &head, &[])?;
    assert_eq!(report["hidden_from_status"], json!(["docs/guide.txt"]));

    f.cleanup(2, &f.tree, &f.base, &[])?;
    f.cleanup(2, &f.repo, &head, &[])?;
    write(&f.tree, "note.txt", "untracked\n")?;
    f.cleanup(2, &f.tree, &head, &[])?;
    Ok(())
}

#[test]
fn cleanup_blocks_redirected_and_misplaced_worktrees() -> Result<()> {
    let f = Fixture::new()?;
    let alias = f.home.join("worktrees").join("alias");
    link_dir(&alias, &f.tree)?;
    assert_eq!(f.hygiene(1, &[])?["reasons"], json!(["unregistered_entry"]));
    f.cleanup(2, &alias, &f.base, &[])?;

    // A registered path that was replaced with a link to its moved folder.
    let moved = f.home.join("moved");
    fs::rename(&f.tree, &moved)?;
    link_dir(&f.tree, &moved)?;
    f.cleanup(2, &f.tree, &f.base, &[])?;

    let stray = f.home.join("stray");
    git(
        &f.repo,
        &["worktree", "add", "--detach", stray.to_str().unwrap()],
    )?;
    let report = f.cleanup(1, &stray, &f.base, &[])?;
    assert_eq!(report["reasons"], json!(["outside_worktrees_folder"]));
    Ok(())
}

#[test]
fn case_a_rejects_changes_outside_the_node() -> Result<()> {
    let f = Fixture::new()?;
    let reviewed = commit(&f.tree, &[("docs/guide.txt", "unrelated\n")])?;
    let report = f.check(1, &reviewed, None)?;
    assert_eq!(report["case"], "A");
    assert_eq!(report["outside_allowed"], json!(["docs/guide.txt"]));
    assert_eq!(report["reasons"], json!(["outside_allowed_paths"]));
    assert_eq!(report["next"], "reconcile_allowed_paths_before_promotion");

    // An allowed shared file was already reviewed, so Case A keeps it.
    let f = Fixture::new()?;
    let reviewed = commit(&f.tree, &[("src/chat/Cargo.toml", "[package]\n")])?;
    let report = f.check(0, &reviewed, None)?;
    assert_eq!(report["shared"], json!(["src/chat/Cargo.toml"]));
    Ok(())
}

#[test]
fn amended_candidate_on_a_still_trunk_is_case_c() -> Result<()> {
    let f = Fixture::new()?;
    let reviewed = f.review()?;
    // Identical content under a new commit is still not the reviewed head.
    git(&f.tree, &["commit", "--amend", "-m", "reworded"])?;
    let head = git(&f.tree, &["rev-parse", "HEAD"])?;
    let report = f.check(1, &reviewed, Some(&head))?;
    assert_eq!(report["case"], "C");
    assert_eq!(report["delta_equal"], true);
    assert_eq!(report["case_b_eligible"], false);
    assert_eq!(
        report["reasons"],
        json!(["candidate_differs_from_reviewed"])
    );
    Ok(())
}

#[test]
fn folder_replaced_by_a_file_or_symlink_overlaps() -> Result<()> {
    for (mode, pattern) in [
        ("100644", "src/chat/"),
        ("100644", "src/chat/*.py"),
        ("120000", "src/chat/"),
        ("120000", "src/chat/*.py"),
    ] {
        let f = Fixture::new()?;
        f.set_nodes(&[node(json!({"allowed_paths": [pattern]}))])?;
        let reviewed = f.review()?;
        git(&f.repo, &["rm", "-r", "src/chat"])?;
        let blob = git(&f.repo, &["rev-parse", "HEAD:docs/guide.txt"])?;
        let entry = format!("{mode},{blob},src/chat");
        git(&f.repo, &["update-index", "--add", "--cacheinfo", &entry])?;
        git(&f.repo, &["commit", "-m", "replace"])?;
        git(&f.repo, &["reset", "--hard"])?;
        let report = f.check(1, &reviewed, None)?;
        assert!(
            list(&report["overlap"]).contains(&"src/chat"),
            "{mode} {pattern}: {report}"
        );
    }
    // No deleted child gives it away when the folder does not exist yet.
    let f = Fixture::new()?;
    let mut file: Value = serde_json::from_slice(&fs::read(&f.nodes)?)?;
    file["nodes"][0]["contract_paths"] = json!(["src/later/"]);
    file["shared_paths"] = json!(["db/schema/"]);
    fs::write(&f.nodes, file.to_string())?;
    let reviewed = f.review()?;
    commit(&f.repo, &[("src/later", "file\n"), ("db/schema", "file\n")])?;
    let report = f.check(1, &reviewed, None)?;
    assert_eq!(report["overlap"], json!(["src/later"]));
    assert_eq!(report["shared"], json!(["db/schema"]));
    Ok(())
}

#[test]
fn wildcard_folder_replaced_by_a_file_or_symlink_needs_review() -> Result<()> {
    for mode in ["100644", "120000"] {
        for pattern in ["lib/*/x.py", "lib/**/x.py"] {
            for field in ["contract_paths", "shared_paths"] {
                let f = Fixture::new()?;
                let mut file: Value = serde_json::from_slice(&fs::read(&f.nodes)?)?;
                let owner = match field {
                    "shared_paths" => &mut file,
                    _ => &mut file["nodes"][0],
                };
                owner[field] = json!([pattern]);
                fs::write(&f.nodes, file.to_string())?;
                let reviewed = f.review()?;
                let blob = git(&f.repo, &["rev-parse", "HEAD:docs/guide.txt"])?;
                let entry = format!("{mode},{blob},lib/foo");
                git(&f.repo, &["update-index", "--add", "--cacheinfo", &entry])?;
                git(&f.repo, &["commit", "-m", "occupy"])?;
                git(&f.repo, &["reset", "--hard"])?;
                let head = f.rebase()?;
                let report = f.check(1, &reviewed, Some(&head))?;
                assert_eq!(report["case"], "C");
                let (list, reason) = match field {
                    "shared_paths" => ("shared", "shared_path_changed"),
                    _ => ("overlap", "trunk_overlaps_node"),
                };
                assert_eq!(report[list], json!(["lib/foo"]), "{mode} {pattern}");
                assert_eq!(report["reasons"], json!([reason]));
            }
        }
    }
    Ok(())
}

/// Uncommitted work as an engine run leaves it at PASS: edited, added, deleted and ignored.
fn dirty_pass(f: &Fixture) -> Result<String> {
    write(&f.tree, "src/chat/a.py", "if x:\n    three()\n")?;
    write(&f.tree, "src/chat/new/b.py", "new\n")?;
    write(&f.tree, "src/chat/staged.py", "staged\n")?;
    git(&f.tree, &["add", "src/chat/staged.py"])?;
    write(&f.tree, "src/chat/staged.py", "staged, then edited\n")?;
    fs::remove_file(f.tree.join("src/api/types.rs"))?;
    write(&f.tree, ".env", "TOKEN=example\n")?;
    f.set_nodes(&[node(
        json!({"allowed_paths": ["src/"], "contract_paths": []}),
    )])?;
    let before = f.contents()?;
    let tree = tree_id(&f.tree, &snapshot_worktree(&f.tree)?)?;
    f.assert_unchanged(&before, "computing the tree changed a file")?;
    Ok(tree)
}

fn check_tree(f: &Fixture, code: i32, reviewed: &str, tree: &str) -> Result<Value> {
    let (repo, nodes) = (f.repo.to_str().unwrap(), f.nodes.to_str().unwrap());
    f.run(
        code,
        &[
            "check",
            "--repo",
            repo,
            "--nodes",
            nodes,
            "--node",
            "N1",
            "--base",
            &f.base,
            "--reviewed",
            reviewed,
            "--pass-tree",
            tree,
        ],
    )
}

#[test]
fn committing_passed_content_unchanged_keeps_its_tree() -> Result<()> {
    let f = Fixture::new()?;
    let tree = dirty_pass(&f)?;
    let head = commit(&f.tree, &[])?;
    assert_eq!(git(&f.tree, &["rev-parse", "HEAD^{tree}"])?, tree);
    let report = check_tree(&f, 0, &head, &tree)?;
    assert_eq!(report["case"], "A");
    assert_eq!(report["pass_tree_equal"], true);
    assert_eq!(f.check(0, &head, None)?["pass_tree_equal"], Value::Null);
    for bad in ["HEAD", &tree[..12], "--all"] {
        let flag = format!("--pass-tree={bad}");
        let (repo, nodes) = (f.repo.to_str().unwrap(), f.nodes.to_str().unwrap());
        let mut args = vec!["check", "--repo", repo, "--nodes", nodes, "--node", "N1"];
        args.extend(["--base", &f.base, "--reviewed", &head, &flag]);
        assert_eq!(f.run(2, &args)?["case"], "BLOCKED");
    }

    // A clean checkout already has the tree of its commit.
    assert_eq!(tree_id(&f.tree, &snapshot_worktree(&f.tree)?)?, tree);
    Ok(())
}

#[test]
fn any_difference_between_pass_and_commit_is_blocked() -> Result<()> {
    type Change = fn(&Fixture) -> Result<()>;
    let changes: [(&str, Change); 5] = [
        ("one byte", |f| {
            write(&f.tree, "src/chat/a.py", "if x:\n    three( )\n")
        }),
        ("mode", |f| {
            git(&f.tree, &["config", "core.fileMode", "false"])?;
            git(&f.tree, &["add", "-A"])?;
            git(&f.tree, &["update-index", "--chmod=+x", "src/chat/a.py"])?;
            Ok(())
        }),
        ("new file", |f| write(&f.tree, "src/chat/late.py", "")),
        ("lost file", |f| {
            Ok(fs::remove_file(f.tree.join("src/chat/new/b.py"))?)
        }),
        ("ignored file added", |f| {
            git(&f.tree, &["add", "-f", ".env"]).map(drop)
        }),
    ];
    for (name, change) in changes {
        let f = Fixture::new()?;
        let tree = dirty_pass(&f)?;
        change(&f)?;
        let head = commit(&f.tree, &[])?;
        let report = check_tree(&f, 2, &head, &tree)?;
        assert_eq!(report["case"], "BLOCKED", "{name}");
        let reason = list(&report["reasons"])[0];
        assert!(reason.starts_with("pass_tree_mismatch"), "{name}: {reason}");
    }
    Ok(())
}

#[test]
fn nested_worktrees_are_misplaced() -> Result<()> {
    for inside_repo in [true, false] {
        let f = Fixture::new()?;
        fs::create_dir_all(f.repo.join(".git/info"))?;
        fs::write(f.repo.join(".git/info/exclude"), "worktrees/\n")?;
        let outer = if inside_repo { &f.repo } else { &f.tree };
        let nested = outer.join("worktrees").join("nested");
        let path = nested.to_str().unwrap();
        git(&f.repo, &["worktree", "add", "-b", "feat/nested", path])?;
        f.set_nodes(&[
            node(json!({})),
            node(json!({"id": "N2", "branch": "feat/nested", "allowed_paths": ["docs/"]})),
        ])?;
        let report = f.hygiene(1, &[])?;
        assert_eq!(report["reasons"], json!(["outside_worktrees_folder"]));
        let report = f.cleanup(1, &nested, &f.base, &[])?;
        assert_eq!(report["reasons"], json!(["outside_worktrees_folder"]));
        // Removing the outer worktree would take the nested one with it.
        f.cleanup(if inside_repo { 3 } else { 1 }, &f.tree, &f.base, &[])?;
    }
    Ok(())
}

#[test]
fn cleanup_makes_its_trunk_explicit() -> Result<()> {
    let f = Fixture::new()?;
    let head = f.review()?;
    let missing = "confirm_trunk_branch_without_remote_head";
    let report = f.cleanup(1, &f.tree, &head, &[])?;
    assert_eq!(report["trunk_branch"], "refs/heads/main");
    assert!(list(&report["manual"]).contains(&missing));

    // Another checked-out branch holds the head although main does not.
    git(&f.repo, &["switch", "-c", "feat/other"])?;
    git(&f.repo, &["merge", "--ff-only", BRANCH])?;
    let report = f.cleanup(3, &f.tree, &head, &[])?;
    assert_eq!(report["trunk_branch"], "refs/heads/feat/other");
    assert!(list(&report["manual"]).contains(&missing));
    let report = f.cleanup(1, &f.tree, &head, &["--trunk", "main"])?;
    assert_eq!(report["reasons"], json!(["head_not_in_trunk"]));
    assert!(!list(&report["manual"]).contains(&missing));
    let line = Command::new(env!("CARGO_BIN_EXE_chaldea-runtime"))
        .args(["trunk", "cleanup", "--trunk", "main", "--head", &head])
        .arg("--repo")
        .arg(&f.repo)
        .arg("--worktree")
        .arg(&f.tree)
        .output()?;
    assert!(String::from_utf8(line.stdout)?.contains("trunk_branch=refs/heads/main"));

    // Every branch contains itself.
    f.cleanup(2, &f.tree, &head, &["--trunk", BRANCH])?;
    let copy = format!("refs/remotes/origin/{BRANCH}");
    git(&f.repo, &["update-ref", &copy, &head])?;
    f.cleanup(2, &f.tree, &head, &["--trunk", &copy])?;
    f.cleanup(2, &f.tree, &head, &["--trunk", "missing"])?;
    f.cleanup(2, &f.tree, &head, &["--trunk=--all"])?;

    // The remote default overrides the guess but not an explicit choice.
    git(&f.repo, &["update-ref", "refs/remotes/origin/main", "main"])?;
    let remote_head = "refs/remotes/origin/HEAD";
    git(
        &f.repo,
        &["symbolic-ref", remote_head, "refs/remotes/origin/main"],
    )?;
    f.cleanup(2, &f.tree, &head, &[])?;
    let report = f.cleanup(3, &f.tree, &head, &["--trunk", "feat/other"])?;
    assert!(list(&report["manual"]).contains(&"confirm_trunk_differs_from_remote_default"));
    git(&f.repo, &["switch", "main"])?;
    git(&f.repo, &["merge", "--ff-only", BRANCH])?;
    let report = f.cleanup(3, &f.tree, &head, &[])?;
    assert!(!list(&report["manual"]).contains(&missing));
    Ok(())
}

#[test]
fn hygiene_separates_local_branches_from_worktrees() -> Result<()> {
    let f = Fixture::new()?;
    git(&f.repo, &["branch", "old/merged"])?;
    commit(&f.tree, &[("src/chat/b.py", "new\n")])?;
    git(&f.repo, &["branch", "old/open", BRANCH])?;
    let report = f.hygiene(0, &[])?;
    assert_eq!(
        report["unlisted_local_branches"],
        json!([{"branch": "refs/heads/old/merged", "merged": true},
            {"branch": "refs/heads/old/open", "merged": false}])
    );
    let path = f.home.join("worktrees").join("old");
    git(
        &f.repo,
        &["worktree", "add", path.to_str().unwrap(), "old/open"],
    )?;
    let report = f.hygiene(1, &[])?;
    assert_eq!(report["reasons"], json!(["unlisted_worktree_branch"]));

    // A remote trunk does not make the local trunk checkout an unknown branch.
    let f = Fixture::new()?;
    git(&f.repo, &["update-ref", "refs/remotes/origin/main", "main"])?;
    let mut file: Value = serde_json::from_slice(&fs::read(&f.nodes)?)?;
    file["trunk"] = json!("refs/remotes/origin/main");
    fs::write(&f.nodes, file.to_string())?;
    f.hygiene(0, &[])?;
    Ok(())
}

#[test]
fn forced_color_does_not_fake_equal_patches() -> Result<()> {
    let f = Fixture::new()?;
    git(&f.repo, &["config", "color.ui", "always"])?;
    let reviewed = f.review()?;
    commit(&f.repo, &[("docs/guide.txt", "updated\n")])?;
    let head = f.rebase()?;
    let report = f.check(3, &reviewed, Some(&head))?;
    assert_eq!(report["patch_id_verbatim_equal"], true);
    write(&f.tree, "src/chat/b.py", "different\n")?;
    git(&f.tree, &["commit", "-a", "--amend", "--no-edit"])?;
    let head = git(&f.tree, &["rev-parse", "HEAD"])?;
    let report = f.check(1, &reviewed, Some(&head))?;
    assert_eq!(report["patch_id_verbatim_equal"], false);
    assert_eq!(report["delta_equal"], false);
    Ok(())
}
