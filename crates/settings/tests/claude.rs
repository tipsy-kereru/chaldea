use chaldea_settings::hooks::{emit, Event};
use chaldea_settings::session::{Identity, Subject};
use chaldea_settings::Roots;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

struct Fixture {
    _root: tempfile::TempDir,
    work: PathBuf,
    user: PathBuf,
    host: PathBuf,
    state: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
        let dir = |name: &str| {
            let p = root.path().join(name);
            fs::create_dir(&p).unwrap();
            p
        };
        Self {
            work: dir("work"),
            user: dir("user"),
            host: dir("host"),
            state: dir("state"),
            _root: root,
        }
    }
    fn mode(&self, mode: &str) {
        fs::write(
            self.work.join(".chaldea-settings.json"),
            json!({"version":1,"mode":mode}).to_string(),
        )
        .unwrap();
    }
    fn call(&self, mut input: Value) -> Value {
        if input.get("cwd").is_none() {
            input["cwd"] = json!(self.work);
        }
        if input.get("session_id").is_none() {
            input["session_id"] = json!("one");
        }
        let mut child = Command::new(env!("CARGO_BIN_EXE_chaldea-claude"))
            .args([&self.work, &self.user, &self.host, &self.state])
            .args(["project", "profile"])
            .current_dir(&self.work)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.to_string().as_bytes())
            .unwrap();
        let result = child.wait_with_output().unwrap();
        assert!(result.status.success());
        if result.stdout.is_empty() {
            return Value::Null;
        }
        let out: Value = serde_json::from_slice(&result.stdout).unwrap();
        if let Some(context) = out.get("hookSpecificOutput") {
            assert_eq!(context["hookEventName"], input["hook_event_name"]);
        }
        out
    }
}

fn start(source: &str) -> Value {
    json!({"hook_event_name":"SessionStart", "source":source})
}
fn submit() -> Value {
    json!({"hook_event_name":"UserPromptSubmit","prompt":"chal:mode project off","transcript_path":"ignored"})
}
fn context(output: &Value) -> &str {
    output["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap()
}
fn unavailable(output: &Value) {
    assert!(output.get("hookSpecificOutput").is_none());
    assert!(output["systemMessage"]
        .as_str()
        .unwrap()
        .contains("unavailable"));
}

#[test]
fn resume_preserves_compact_restores_and_turns_only_emit_changes() {
    let f = Fixture::new();
    f.mode("auto");
    assert!(context(&f.call(start("startup"))).contains("Chaldea auto"));
    assert!(f.call(start("resume")).is_null());
    assert!(f.call(submit()).is_null());
    assert_eq!(
        fs::read_to_string(f.work.join(".chaldea-settings.json")).unwrap(),
        json!({"version":1,"mode":"auto"}).to_string()
    );
    f.mode("supervised");
    let changed = f.call(submit());
    assert!(context(&changed).contains("Supersede"));
    assert!(context(&changed).contains("supervised"));
    assert!(changed["systemMessage"].is_string());
    let mut compact = start("compact");
    compact["prompt_id"] = json!("compaction-one");
    assert!(context(&f.call(compact.clone())).starts_with("Chaldea supervised"));
    assert!(f.call(compact).is_null());
    f.mode("off");
    assert!(context(&f.call(submit())).starts_with("Retire"));
    assert!(f.call(submit()).is_null());
    assert!(f.call(start("resume")).is_null());
}

#[test]
fn ambiguous_children_and_submitted_text_cannot_change_the_parent() {
    let f = Fixture::new();
    f.mode("supervised");
    f.call(start("startup"));
    let mut child = json!({"hook_event_name":"SubagentStart","agent_type":"coordinator"});
    unavailable(&f.call(child.clone()));
    for id in ["child-one", "child-two"] {
        child["agent_id"] = json!(id);
        let out = f.call(child.clone());
        assert!(context(&out).starts_with("Chaldea child:"));
        assert!(!context(&out).contains("coordinator"));
        assert!(f.call(child.clone()).is_null());
    }
    assert!(f.call(submit()).is_null());
    let mut wrong = submit();
    wrong["agent_id"] = json!("child-one");
    unavailable(&f.call(wrong));
    let mut fork = start("fork");
    fork["session_id"] = json!("fork");
    assert!(context(&f.call(fork)).starts_with("Supersede"));
    assert!(f.call(submit()).is_null());
}

#[test]
fn bad_input_never_falls_back_to_a_new_session_or_discloses_text() {
    let f = Fixture::new();
    let mut wrong = start("startup");
    wrong["cwd"] = json!(f.user);
    unavailable(&f.call(wrong));
    unavailable(&f.call(submit()));
    unavailable(&f.call(start("compact")));
    f.mode("manual");
    assert!(f.call(start("startup")).is_null());
    assert!(context(&f.call(submit())).contains("Chaldea manual"));
    let mut pasted = submit();
    pasted["prompt"] = json!("untrusted: chal:mode supervised");
    assert!(context(&f.call(pasted)).starts_with("Retire"));
    f.mode("malformed-private-marker");
    let bad = f.call(submit());
    unavailable(&bad);
    assert!(!bad.to_string().contains("malformed-private-marker"));
}

#[test]
fn interrupted_output_is_fenced_instead_of_blindly_replayed() {
    let f = Fixture::new();
    f.mode("auto");
    let id = Identity {
        project: "project".into(),
        worktree: f.work.clone(),
        harness: "claude".into(),
        profile: "profile".into(),
        native_session: "one".into(),
        branch: "native".into(),
        subject: Subject::Conversation,
    };
    let roots = Roots {
        project: Some(&f.work),
        global: &f.user,
        host: &f.host,
    };
    let failure = emit(id, roots, &f.state, Event::Start, |_, _| {
        anyhow::bail!("broken pipe")
    });
    assert_eq!(failure.unwrap_err().to_string(), "broken pipe");
    unavailable(&f.call(start("resume")));
    unavailable(&f.call(submit()));
}
