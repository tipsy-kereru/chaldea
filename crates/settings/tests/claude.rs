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
    fn call(&self, input: Value) -> Value {
        self.invoke(env!("CARGO_BIN_EXE_chaldea-claude"), input)
    }
    fn codex(&self, input: Value) -> Value {
        self.invoke(env!("CARGO_BIN_EXE_chaldea-codex"), input)
    }
    fn agy(&self, mut input: Value) -> Value {
        if input.get("workspacePaths").is_none() {
            input["workspacePaths"] = json!([self.work]);
        }
        self.invoke(env!("CARGO_BIN_EXE_chaldea-agy"), input)
    }
    fn invoke(&self, binary: &str, mut input: Value) -> Value {
        if input.get("cwd").is_none() {
            input["cwd"] = json!(self.work);
        }
        if input.get("session_id").is_none() && input.get("hookEventName").is_none() {
            input["session_id"] = json!("one");
        }
        let mut child = Command::new(binary)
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
        if !result.status.success() && binary == env!("CARGO_BIN_EXE_chaldea-agy") {
            assert_eq!(result.status.code(), Some(1));
            assert!(result.stdout.is_empty());
            return json!({"failed":true});
        }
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

#[test]
fn managed_turn_suppresses_standalone_hooks_before_identity_or_journal_access() {
    for binary in [
        env!("CARGO_BIN_EXE_chaldea-claude"),
        env!("CARGO_BIN_EXE_chaldea-codex"),
        env!("CARGO_BIN_EXE_chaldea-agy"),
    ] {
        let mut child = Command::new(binary)
            .env("CHALDEA_MANAGED_TURN", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(br#"{"prompt":"not an assignment"}"#)
            .unwrap();
        let result = child.wait_with_output().unwrap();
        assert!(result.status.success() && result.stdout.is_empty() && result.stderr.is_empty());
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

fn compact(id: &str) -> Value {
    json!({"hook_event_name":"SessionStart","source":"compact","prompt_id":id})
}

#[test]
fn compact_with_unreadable_preferences_restores_once_after_repair() {
    let f = Fixture::new();
    f.mode("auto");
    f.call(start("startup"));
    f.mode("bad");
    unavailable(&f.call(compact("A")));
    f.mode("auto");
    assert!(context(&f.call(submit())).starts_with("Chaldea auto"));
    assert!(f.call(start("resume")).is_null());
    assert!(f.call(compact("A")).is_null());
}

#[test]
fn delayed_compaction_replay_neither_repeats_nor_hides_retirement() {
    let f = Fixture::new();
    f.mode("auto");
    f.call(start("startup"));
    for id in ["A", "B"] {
        assert!(context(&f.call(compact(id))).starts_with("Chaldea auto"));
    }
    assert!(f.call(compact("A")).is_null());
    f.mode("off");
    assert!(context(&f.call(compact("A"))).starts_with("Retire"));
    assert!(f.call(submit()).is_null());
}

#[test]
fn corrupt_history_cannot_turn_a_delayed_callback_into_context_loss() {
    use sha2::{Digest, Sha256};
    let f = Fixture::new();
    f.mode("auto");
    assert!(context(&f.call(compact("A"))).contains("Chaldea auto"));
    let path = fs::read_dir(&f.state)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().ends_with(".emission.json"))
        .unwrap();
    let original: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    f.mode("off");
    let excessive: Vec<_> = (0..129).map(|n| format!("{n:064x}")).collect();
    for history in [
        json!(["z".repeat(64)]),
        json!(["A".repeat(64)]),
        json!(["0".repeat(63)]),
        json!(excessive),
        json!(["0".repeat(64)]),
    ] {
        let mut record = original.clone();
        record["journal"]["compactions"] = history.clone();
        // Exercise structural checks with a matching checksum, and damage
        // a syntactically valid digest without updating its checksum.
        if history != json!(["0".repeat(64)]) {
            let hash = Sha256::digest(serde_json::to_vec(&record["journal"]).unwrap());
            record["sha256"] = json!(format!("{hash:x}"));
        }
        let bad = serde_json::to_vec(&record).unwrap();
        fs::write(&path, &bad).unwrap();
        unavailable(&f.call(compact("A")));
        unavailable(&f.call(submit()));
        assert_eq!(fs::read(&path).unwrap(), bad);
    }
}

#[test]
fn oversized_submit_is_not_accepted_or_truncated() {
    let f = Fixture::new();
    f.mode("auto");
    f.call(start("startup"));
    let mut input = json!({"cwd": f.work, "session_id":"one", "hook_event_name":"UserPromptSubmit","prompt":""});
    let length = 1024 * 1024 - input.to_string().len();
    input["prompt"] = json!("x".repeat(length));
    assert!(f.call(input.clone()).is_null());
    input["prompt"] = json!("x".repeat(length + 1));
    unavailable(&f.call(input));
    assert!(f.call(submit()).is_null());
}

#[test]
fn compact_capacity_fences_instead_of_forgetting_earlier_ids() {
    let f = Fixture::new();
    f.mode("off");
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
    for index in 0..128 {
        emit(
            id.clone(),
            roots,
            &f.state,
            Event::Compact(&index.to_string()),
            |_, _| panic!("off"),
        )
        .unwrap();
    }
    f.mode("auto");
    assert!(context(&f.call(compact("0"))).starts_with("Chaldea auto"));
    unavailable(&f.call(compact("128")));
    unavailable(&f.call(submit()));
}

fn post(turn: &str) -> Value {
    json!({"hook_event_name":"PostCompact","trigger":"manual","turn_id":turn})
}

fn codex_submit() -> Value {
    let mut event = submit();
    event["turn_id"] = json!("current");
    event
}

#[test]
fn codex_pairs_loss_with_next_context_without_replaying_or_touching_claude() {
    let f = Fixture::new();
    f.mode("supervised");
    f.call(start("startup"));
    unavailable(&f.codex(post("A")));
    unavailable(&f.codex(start("compact")));
    assert!(context(&f.codex(start("startup"))).starts_with("Chaldea supervised"));
    unavailable(&f.codex(compact("not-a-codex-id")));
    for turn in ["A", "B"] {
        assert!(f.codex(post(turn)).is_null());
        assert!(context(&f.codex(start("compact"))).starts_with("Chaldea supervised"));
        assert!(f.codex(start("compact")).is_null());
        assert!(f.codex(start("resume")).is_null());
    }
    unavailable(&f.codex(post("A")));
    assert!(f.codex(start("compact")).is_null());
    f.mode("off");
    assert!(context(&f.codex(codex_submit())).starts_with("Retire"));
    assert!(f.codex(codex_submit()).is_null());
    assert!(context(&f.call(submit())).starts_with("Retire"));
    unavailable(&f.call(post("C")));
}

#[test]
fn codex_restores_after_repair_and_rejects_missing_or_wrong_event_metadata() {
    let f = Fixture::new();
    f.mode("auto");
    f.codex(start("startup"));
    unavailable(&f.codex(submit()));
    unavailable(&f.codex(post("")));
    let mut wrong = post("T");
    wrong["trigger"] = json!("unknown");
    unavailable(&f.codex(wrong));
    assert!(f.codex(codex_submit()).is_null());
    f.mode("broken");
    let mut loss = post("T");
    loss["trigger"] = json!("auto");
    assert!(f.codex(loss).is_null());
    unavailable(&f.codex(start("compact")));
    f.mode("auto");
    assert!(context(&f.codex(codex_submit())).starts_with("Chaldea auto"));
    assert!(f.codex(start("compact")).is_null());
}

#[test]
fn codex_child_prompts_and_forks_cannot_consume_parent_changes() {
    let f = Fixture::new();
    f.mode("supervised");
    f.codex(start("startup"));
    let mut child =
        json!({"hook_event_name":"SubagentStart","turn_id":"T","agent_type":"coordinator"});
    unavailable(&f.codex(child.clone()));
    child["agent_id"] = json!("child");
    assert!(context(&f.codex(child.clone())).starts_with("Chaldea child:"));
    assert!(f.codex(child.clone()).is_null());
    f.mode("auto");
    child["hook_event_name"] = json!("UserPromptSubmit");
    child["prompt"] = json!("chal:mode project off");
    assert!(f.codex(child.clone()).is_null());
    child.as_object_mut().unwrap().remove("agent_id");
    unavailable(&f.codex(child));
    let mut fork = start("fork");
    fork["session_id"] = json!("fork");
    assert!(context(&f.codex(fork.clone())).starts_with("Supersede"));
    assert!(f.codex(fork).is_null());
    let change = f.codex(codex_submit());
    assert!(context(&change).contains("Chaldea auto"));
    assert!(!context(&change).contains("fresh session"));
    assert!(change["systemMessage"].is_string());
    assert!(f.codex(codex_submit()).is_null());
}

fn agy_event(name: &str) -> Value {
    let root = "dae45d9e-fdec-4c11-82ca-cc52ac91275e";
    json!({"hookEventName":name,"rootConversationId":root,"conversationId":root,
           "invocationNum":0,"initialNumSteps":1,"lastUserInput":"text"})
}

fn injected(out: &Value) -> &str {
    let steps = out["injectSteps"].as_array().unwrap();
    assert_eq!(steps.len(), 1);
    steps[0]["systemMessage"]["systemMessage"].as_str().unwrap()
}

#[test]
fn agy_repeated_invocations_resume_changes_and_retirement() {
    let f = Fixture::new();
    f.mode("auto");
    let mut pre = agy_event("PreInvocation");
    assert_eq!(f.agy(pre.clone())["failed"], true);
    assert!(injected(&f.agy(agy_event("SessionStart"))).contains("Chaldea auto"));
    for n in [0, 1, 2, 0] {
        pre["invocationNum"] = json!(n);
        assert!(f.agy(pre.clone()).is_null());
    }
    f.mode("supervised");
    pre["lastUserInput"] = json!("chal:mode project off");
    assert!(injected(&f.agy(pre.clone())).contains("Chaldea supervised"));
    assert!(f.agy(pre.clone()).is_null());
    f.mode("off");
    assert!(injected(&f.agy(pre.clone())).starts_with("Retire"));
    assert!(f.agy(pre).is_null());
}

#[test]
fn agy_child_restriction_is_separate_and_ambiguous_roots_are_rejected() {
    let f = Fixture::new();
    f.mode("supervised");
    let mut input = agy_event("SessionStart");
    f.agy(input.clone());
    input["conversationId"] = json!("01234567-abcd-4456-a678-123456789abc");
    assert!(injected(&f.agy(input.clone())).starts_with("Chaldea child:"));
    input["hookEventName"] = json!("PreInvocation");
    assert!(f.agy(input.clone()).is_null());
    for wrong in [json!(null), json!(""), json!("not-a-uuid")] {
        input["rootConversationId"] = wrong;
        assert_eq!(f.agy(input.clone())["failed"], true);
    }
    let mut pre = agy_event("PreInvocation");
    pre["workspacePaths"] = json!([f.work, f.user]);
    assert_eq!(f.agy(pre)["failed"], true);
    assert!(f.agy(agy_event("PreInvocation")).is_null());
}

#[test]
fn agy_refreshes_even_the_compaction_request_before_forgetting_context() {
    let f = Fixture::new();
    f.mode("supervised");
    f.agy(agy_event("SessionStart"));
    let mut request = agy_event("PreInvocation");
    request["lastUserInput"] = json!("/compact");
    let mut stop = agy_event("Stop");
    stop["lastUserInput"] = json!("/compact");
    stop["terminationReason"] = json!("TERMINAL_CUSTOM_HOOK");
    stop["fullyIdle"] = json!(true);
    stop["continuationActive"] = json!(false);
    stop["error"] = json!("");
    f.mode("off");
    assert!(injected(&f.agy(request.clone())).starts_with("Retire"));
    assert!(f.agy(request.clone()).is_null());
    assert!(f.agy(stop.clone()).is_null());
    assert!(f.agy(agy_event("PreInvocation")).is_null());

    f.mode("auto");
    request["initialNumSteps"] = json!(4);
    assert!(injected(&f.agy(request.clone())).starts_with("Chaldea auto"));
    assert!(f.agy(stop.clone()).is_null());
    assert!(injected(&f.agy(agy_event("PreInvocation"))).starts_with("Chaldea auto"));
    f.mode("off");
    assert!(injected(&f.agy(request)).starts_with("Retire"));
    assert!(f.agy(stop).is_null());
    assert!(f.agy(agy_event("PreInvocation")).is_null());
}

#[test]
fn agy_only_a_paired_successful_manual_compaction_restores_once() {
    let f = Fixture::new();
    f.mode("auto");
    f.agy(agy_event("SessionStart"));
    let pre = agy_event("PreInvocation");
    let mut request = pre.clone();
    request["lastUserInput"] = json!("/compact");
    let mut stop = agy_event("Stop");
    stop["lastUserInput"] = json!("/compact");
    stop["terminationReason"] = json!("TERMINAL_CUSTOM_HOOK");
    stop["error"] = json!("");
    stop["fullyIdle"] = json!(true);
    stop["continuationActive"] = json!(false);
    assert!(f.agy(stop.clone()).is_null());
    assert!(f.agy(pre.clone()).is_null());
    for (index, (k, v)) in [
        ("error", json!("failed")),
        ("fullyIdle", json!(false)),
        ("continuationActive", json!(true)),
        ("terminationReason", json!("NO_TOOL_CALL")),
        ("lastUserInput", json!("quoted /compact")),
    ]
    .into_iter()
    .enumerate()
    {
        let mut failed = stop.clone();
        failed[k] = v;
        request["initialNumSteps"] = json!(index);
        assert!(f.agy(request.clone()).is_null());
        assert!(f.agy(failed).is_null());
        assert!(f.agy(stop.clone()).is_null());
        assert!(f.agy(pre.clone()).is_null());
    }
    request["initialNumSteps"] = json!(21);
    assert!(f.agy(request.clone()).is_null());
    assert!(f.agy(pre.clone()).is_null());
    assert!(f.agy(stop.clone()).is_null());
    assert!(f.agy(pre.clone()).is_null());
    request["initialNumSteps"] = json!(25);
    assert!(f.agy(request.clone()).is_null());
    assert!(f.agy(stop.clone()).is_null());
    assert!(injected(&f.agy(pre.clone())).starts_with("Chaldea auto"));
    assert!(f.agy(request).is_null());
    assert!(f.agy(stop).is_null());
    assert!(f.agy(pre).is_null());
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
