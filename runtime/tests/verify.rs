//! Exercise the real verifier against an isolated checkout, never an installed profile.
use anyhow::{ensure, Result};
use chaldea_runtime::disk_gate::{git_command, snapshot_worktree};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::Command,
};

struct Fixture {
    _temp: tempfile::TempDir,
    tree: PathBuf,
    file: PathBuf,
    profile: Value,
}

impl Fixture {
    fn new() -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let tree = root.join("project");
        let host = root.join("host/.config/chaldea");
        fs::create_dir_all(&host)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&host, fs::Permissions::from_mode(0o700))?;
        }
        fs::create_dir_all(tree.join("src"))?;
        fs::create_dir(tree.join("tests"))?;
        fs::write(tree.join(".gitignore"), "/target\n/.config\n/rogue*\n")?;
        fs::write(
            tree.join("Cargo.toml"),
            "[package]\nname='calc'\nversion='0.1.0'\nedition='2021'\n",
        )?;
        fs::write(
            tree.join("Cargo.lock"),
            "version = 3\n\n[[package]]\nname = \"calc\"\nversion = \"0.1.0\"\n",
        )?;
        fs::write(
            tree.join("src/main.rs"),
            r#"fn main() {
    println!("{}", std::env::args().skip(1).map(|a| a.parse::<i32>().unwrap()).sum::<i32>());
}
"#,
        )?;
        fs::write(
            tree.join("tests/cli.rs"),
            r#"#[test]
fn test_add() {
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_calc")).args(["17", "25"]).output().unwrap();
    assert!(result.status.success());
    assert_eq!(String::from_utf8(result.stdout).unwrap().trim(), "42");
}
"#,
        )?;
        for args in [
            &["init", "--template="][..],
            &["add", "."],
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.org",
                "commit",
                "-m",
                "baseline",
            ],
        ] {
            let result = git_command()
                .current_dir(&tree)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", root.join("no-global"))
                .args(args)
                .output()?;
            ensure!(result.status.success(), "git {args:?}: {result:?}");
        }
        let profile = json!({
            "version":1,"approved":true,"worktree":tree,"revision":snapshot_worktree(&tree)?.rev_id,
            "contract":{"version":1,"checks":[{"id":"addition","kind":"test","minimum_executed":1,
                "required_tests":["test_add"],"argv":[env!("CARGO"),"test","--offline","--locked","--test","cli","--","--exact","test_add"]}]},
            "features":[{"id":"sum","kind":"cli","entry":"calc 17 25","prerequisites":[],"source":["src/main.rs"],
                "scenarios":[{"id":"positive","check":"addition","evidence":[]}]}]
        });
        Ok(Self {
            _temp: temp,
            tree,
            file: host.join("verify.json"),
            profile,
        })
    }

    fn invoke(&self, profile: Option<&Path>, code: i32) -> Result<Value> {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_chaldea-runtime"));
        cmd.current_dir(&self.tree)
            .args(["verify", "--worktree", ".", "--json"]);
        if let Some(path) = profile {
            cmd.arg("--profile").arg(path);
        } else {
            let home = self.file.ancestors().nth(3).unwrap();
            cmd.env("HOME", home).env("USERPROFILE", home);
        }
        let out = cmd.output()?;
        assert_eq!(out.status.code(), Some(code), "{out:?}");
        let report: Value = serde_json::from_slice(&out.stdout)?;
        assert_eq!(
            report["verdict"],
            ["PASS", "FAIL", "BLOCKED"][code as usize]
        );
        assert!(!report.to_string().contains("private-marker"));
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private-marker"));
        Ok(report)
    }

    fn run(&self, code: i32) -> Result<Value> {
        fs::write(&self.file, serde_json::to_vec(&self.profile)?)?;
        self.invoke(Some(&self.file), code)
    }
}

#[test]
fn rust_cli_requires_a_real_named_test_and_all_external_gates() -> Result<()> {
    let mut f = Fixture::new()?;
    let report = f.run(0)?;
    assert_eq!(report["checks"][0]["executed"], 1);
    assert_eq!(report["revision"], f.profile["revision"]);
    f.profile["contract"]["checks"][0]["argv"][8] = json!("wrong_filter");
    let empty = f.run(1)?;
    assert_eq!(empty["reason"], "empty-selection");
    assert_eq!(empty["checks"][0]["exit_code"], 0);
    f.profile["contract"]["checks"][0]["argv"][8] = json!("test_add");
    f.profile["contract"]["checks"][0]["required_tests"] = json!(["test_missing"]);
    assert_eq!(f.run(2)?["reason"], "missing-evidence");
    Ok(())
}

#[test]
fn only_the_external_profile_can_approve_a_specific_line() -> Result<()> {
    let mut f = Fixture::new()?;
    let line = "#![allow(dead_code)]";
    fs::write(
        f.tree.join("src/lib.rs"),
        format!("{line}\nfn external() {{}}\n"),
    )?;
    f.profile["revision"] = json!(snapshot_worktree(&f.tree)?.rev_id);
    f.profile["contract"]["suppression_policy"] = json!({"enforce":["lint"]});
    assert_eq!(f.run(2)?["reason"], "unapproved-suppression");
    f.profile["contract"]["suppression_policy"]["exceptions"] = json!([{
        "rule":"lint","path":"src/lib.rs","line":1,"sha256":format!("{:x}",Sha256::digest(line)),
        "reason":"Used by external binding","approved":true
    }]);
    assert_eq!(f.run(0)?["checks"][0]["executed"], 1);
    Ok(())
}

#[test]
fn a_feature_cannot_claim_an_ignored_source() -> Result<()> {
    let mut f = Fixture::new()?;
    fs::write(f.tree.join("rogue.rs"), "unobserved")?;
    f.profile["features"][0]["source"] = json!(["rogue.rs"]);
    assert_eq!(f.run(2)?["reason"], "invalid-feature-map");
    Ok(())
}

#[test]
fn linked_worktree_cannot_launch_a_tool_from_the_main_checkout() -> Result<()> {
    let mut f = Fixture::new()?;
    let tool = f.tree.join(format!("rogue{}", env::consts::EXE_SUFFIX));
    fs::copy(
        chaldea_runtime::adapters::resolve_binary("git", None).unwrap(),
        &tool,
    )?;
    let out = git_command()
        .current_dir(&f.tree)
        .args(["worktree", "add", "--detach", "../linked", "HEAD"])
        .output()?;
    ensure!(out.status.success(), "{out:?}");
    f.tree = f.tree.with_file_name("linked");
    f.profile["worktree"] = json!(f.tree);
    f.profile["contract"]["checks"][0]["argv"] = json!([tool, "--version"]);
    assert_eq!(f.run(2)?["reason"], "unavailable-or-unsafe-program");
    Ok(())
}

#[test]
fn checkout_cannot_supply_authority_or_replace_the_baseline() -> Result<()> {
    let mut f = Fixture::new()?;
    let marker = f.file.with_file_name("private-marker");
    f.profile["contract"]["checks"][0] = json!({"id":"addition", "kind":"command", "minimum_executed":0,
        "required_tests":[], "argv":["git", "init", "--template=", "--bare", "../host/.config/chaldea/private-marker"]});
    let local = f.tree.join(".config/chaldea/verify.json");
    fs::create_dir_all(local.parent().unwrap())?;
    fs::write(&local, serde_json::to_vec(&f.profile)?)?;
    assert_eq!(f.invoke(None, 2)?["revision"], f.profile["revision"]);
    f.invoke(Some(&local), 2)?;
    f.profile["approved"] = json!(false);
    f.run(2)?;
    f.profile["approved"] = json!(true);
    f.profile["contract"]["checks"][0]["argv"][0] =
        json!("tool-that-does-not-exist-private-marker");
    assert_eq!(f.run(2)?["reason"], "unavailable-or-unsafe-program");
    let rogue = f.tree.join(format!("rogue{}", env::consts::EXE_SUFFIX));
    fs::copy(
        chaldea_runtime::adapters::resolve_binary("git", None).unwrap(),
        &rogue,
    )?;
    f.profile["contract"]["checks"][0]["argv"][0] = json!(rogue);
    assert_eq!(f.run(2)?["reason"], "unavailable-or-unsafe-program");
    f.profile["contract"]["checks"][0]["argv"][0] = json!("git");
    f.profile["features"][0]["source"] = json!(["../host/.config/chaldea/verify.json"]);
    assert_eq!(f.run(2)?["reason"], "invalid-feature-map");
    f.profile["features"][0]["source"] = json!(["src/main.rs"]);
    f.profile["features"][0]["kind"] = json!("web");
    for evidence in [
        json!(["screenshot", "e2e"]),
        json!(["screenshot", "console", "../e2e"]),
    ] {
        f.profile["features"][0]["scenarios"][0]["evidence"] = evidence;
        assert_eq!(f.run(2)?["reason"], "invalid-feature-map");
    }
    f.profile["features"] = json!([]);
    fs::write(f.tree.join("src/main.rs"), "fn main() {}\n")?;
    let stale = f.run(2)?;
    assert_eq!(stale["reason"], "revision-mismatch");
    assert_ne!(stale["revision"], f.profile["revision"]);
    assert!(!marker.exists());
    f.profile["revision"] = stale["revision"].clone();
    fs::write(&f.file, serde_json::to_vec(&f.profile)?)?;
    f.invoke(None, 0)?;
    assert!(marker.join("HEAD").is_file());
    Ok(())
}

#[cfg(unix)]
#[test]
fn profile_may_not_redirect_into_checkout() -> Result<()> {
    let f = Fixture::new()?;
    let local = f.tree.join("rogue.json");
    fs::write(&local, serde_json::to_vec(&f.profile)?)?;
    std::os::unix::fs::symlink(&local, &f.file)?;
    assert_eq!(
        f.invoke(Some(&f.file), 2)?["reason"],
        "missing-or-invalid-profile"
    );
    Ok(())
}

// The integration test executable doubles as an approved external API driver.
// It makes two real HTTP requests over loopback, without a service or download.
fn api_probe(check: &str) -> Result<()> {
    let dir = PathBuf::from(env::var_os("CHALDEA_ARTIFACT_DIR").unwrap());
    let invocation = uuid::Uuid::parse_str(&env::var("CHALDEA_INVOCATION")?)?;
    ensure!(
        dir.ends_with(format!("verify-{invocation}")) && fs::read_dir(&dir)?.next().is_none(),
        "Expected a fresh verifier output directory"
    );
    let listener = TcpListener::bind("127.0.0.1:0")?;
    for key in ["success", "failure"] {
        let route = if key == "success" || check == "api-wrong-status" {
            "/sum"
        } else {
            "/missing"
        };
        let mut client = TcpStream::connect(listener.local_addr()?)?;
        write!(client, "GET {route} HTTP/1.0\r\n\r\n")?;
        client.shutdown(std::net::Shutdown::Write)?;
        let (mut server, _) = listener.accept()?;
        let mut request = String::new();
        server.read_to_string(&mut request)?;
        let (status, body) = if request.starts_with("GET /sum ") {
            ("200 OK", "42")
        } else {
            ("404 Not Found", "missing")
        };
        write!(server, "HTTP/1.0 {status}\r\n\r\n{body}")?;
        drop(server);
        let mut response = String::new();
        client.read_to_string(&mut response)?;
        let (header, body) = response.split_once("\r\n\r\n").unwrap();
        let status: u16 = header.split_whitespace().nth(1).unwrap().parse()?;
        let mut receipt = json!({"invocation":env::var("CHALDEA_INVOCATION")?,"revision":env::var("CHALDEA_REVISION")?,
            "check":check,"method":"GET","status":status,"response_sha256":format!("{:x}", Sha256::digest(body))});
        match check {
            "api-old" => receipt["invocation"] = json!("previous-run"),
            "api-secret" => receipt["authorization"] = json!("private-marker"),
            "api-missing" if key == "failure" => continue,
            _ => (),
        }
        serde_json::to_writer(
            fs::File::create_new(dir.join(format!("{key}.json")))?,
            &receipt,
        )?;
    }
    if check == "api-linked" {
        fs::hard_link(dir.join("success.json"), dir.with_extension("copy"))?;
    }
    #[cfg(unix)]
    if check == "api-redirect" {
        let path = dir.join("success.json");
        let other = dir.with_extension("outside");
        fs::rename(&path, &other)?;
        std::os::unix::fs::symlink(other, path)?;
    }
    Ok(())
}

#[test]
fn loopback_api_requires_two_current_private_receipts() -> Result<()> {
    if let Ok(check) = env::var("CHALDEA_CHECK") {
        if check.starts_with("api-") {
            return api_probe(&check);
        }
    }
    let mut f = Fixture::new()?;
    let name = "loopback_api_requires_two_current_private_receipts";
    f.profile["contract"]["checks"][0]["argv"] = json!([env::current_exe()?, "--exact", name]);
    f.profile["contract"]["checks"][0]["required_tests"] = json!([name]);
    f.profile["features"][0]["kind"] = json!("api");
    f.profile["features"][0]["scenarios"][0]["evidence"] = json!(["success", "failure"]);
    for (check, code) in [
        ("api-good", 0),
        ("api-old", 2),
        ("api-secret", 2),
        ("api-linked", 2),
        ("api-missing", 2),
        ("api-wrong-status", 1),
        #[cfg(unix)]
        ("api-redirect", 2),
    ] {
        f.profile["contract"]["checks"][0]["id"] = json!(check);
        f.profile["features"][0]["scenarios"][0]["check"] = json!(check);
        let report = f.run(code)?;
        let row = &report["checks"][0];
        if code == 2 {
            assert_eq!(report["reason"], "invalid-artifacts");
        } else {
            assert_eq!(row["artifacts"].as_array().unwrap().len(), 2);
            for artifact in row["artifacts"].as_array().unwrap() {
                let path = f
                    .file
                    .parent()
                    .unwrap()
                    .join(artifact["ref"].as_str().unwrap());
                let bytes = fs::read(path)?;
                assert_eq!(artifact["sha256"], format!("{:x}", Sha256::digest(&bytes)));
                let receipt: Value = serde_json::from_slice(&bytes)?;
                assert_eq!(receipt["invocation"], row["invocation"]);
                assert_eq!(receipt["revision"], report["revision"]);
            }
        }
    }
    Ok(())
}
