//! Standalone command hooks. Arguments belong to the trusted launcher,
//! not the checkout, environment, transcript or submitted text.
use anyhow::{bail, ensure, Context, Result};
use chaldea_settings::hooks::{emit, Event};
use chaldea_settings::session::{Identity, Subject};
use chaldea_settings::Roots;
use serde::Deserialize;
use serde_json::json;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
struct Input {
    session_id: String,
    cwd: PathBuf,
    hook_event_name: String,
    source: Option<String>,
    prompt_id: Option<String>,
    turn_id: Option<String>,
    trigger: Option<String>,
    prompt: Option<String>,
    agent_id: Option<String>,
    agent_type: Option<String>,
}

fn run(harness: &str, started: &mut bool) -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [tree, global, host, state, project, profile] = args.as_slice() else {
        bail!("expected WORKTREE GLOBAL HOST STATE PROJECT PROFILE");
    };
    let worktree = Path::new(tree);
    const LIMIT: u64 = 1024 * 1024;
    let mut bytes = Vec::new();
    io::stdin().take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= LIMIT, "hook input too large");
    let input: Input = serde_json::from_slice(&bytes)?;
    ensure!(
        worktree.is_absolute()
            && input.cwd.as_os_str() == worktree.as_os_str()
            && std::env::current_dir()?.canonicalize()? == worktree.canonicalize()?,
        "wrong worktree"
    );
    let name = input.hook_event_name.as_str();
    let codex = harness == "codex";
    let turn = input.turn_id.as_deref().unwrap_or_default();
    if codex && name != "SessionStart" {
        ensure!(
            !turn.is_empty()
                && turn.len() <= 256
                && turn.trim() == turn
                && !turn.chars().any(char::is_control),
            "missing turn identity"
        );
        // Codex also submits the child's initial prompt with its parent's
        // session ID. Only SubagentStart can establish the child's section.
        if name == "UserPromptSubmit" && input.agent_id.is_some() && input.agent_type.is_some() {
            return Ok(());
        }
    }
    let (event, subject) = if name == "SubagentStart" {
        let id = input.agent_id.context("missing child identity")?;
        (Event::Child, Subject::Child(id))
    } else {
        ensure!(
            input.agent_id.is_none() && input.agent_type.is_none(),
            "not a standalone main session"
        );
        let event = match name {
            "SessionStart" => match input.source.as_deref() {
                Some("startup" | "clear") => Event::Start,
                Some("resume" | "fork") => Event::Resume,
                Some("compact") if codex => Event::Restore,
                Some("compact") => Event::Compact(
                    input
                        .prompt_id
                        .as_deref()
                        .context("missing compact identity")?,
                ),
                _ => bail!("unknown session source"),
            },
            "PostCompact" if codex => {
                ensure!(
                    matches!(input.trigger.as_deref(), Some("manual" | "auto")),
                    "unknown compaction trigger"
                );
                Event::PostCompact(turn)
            }
            "UserPromptSubmit" => {
                let prompt = input
                    .prompt
                    .as_deref()
                    .context("missing submitted prompt")?
                    .trim_start();
                let explicit = prompt
                    .strip_prefix('/')
                    .unwrap_or(prompt)
                    .starts_with("chal:");
                Event::Submit { explicit }
            }
            _ => bail!("unsupported event"),
        };
        (event, Subject::Conversation)
    };
    let identity = Identity {
        project: project.clone(),
        worktree: worktree.to_owned(),
        harness: harness.into(),
        profile: profile.clone(),
        native_session: input.session_id,
        branch: "native".into(),
        subject,
    };
    let roots = Roots {
        global: Path::new(global),
        project: Some(worktree),
        host: Path::new(host),
    };
    emit(
        identity,
        roots,
        Path::new(state),
        event,
        |context, supersedes| {
            let mut output = json!({"hookSpecificOutput": {"hookEventName": name, "additionalContext": context}});
            if supersedes {
                output["systemMessage"] = json!("Earlier Chaldea reminders may remain in history. Start a fresh session for a clean prompt.");
            }
            let mut stdout = io::stdout().lock();
            *started = true;
            serde_json::to_writer(&mut stdout, &output)?;
            stdout.flush()?;
            Ok(())
        },
    )
}

pub fn main(harness: &str) -> Result<()> {
    if std::env::var_os("CHALDEA_MANAGED_TURN").as_deref() == Some(std::ffi::OsStr::new("1")) {
        io::copy(&mut io::stdin().take(1024 * 1024 + 1), &mut io::sink())?;
        return Ok(());
    }
    let mut started = false;
    if run(harness, &mut started).is_err() {
        if started {
            bail!("Chaldea hook output uncertain; reconcile the private journal");
        }
        // Never echo input or a diagnostic into model context.
        serde_json::to_writer(
            io::stdout(),
            &json!({"systemMessage":
            "Chaldea unavailable. Check the trusted worktree, settings, hook identity and private journal. Reconcile pending output before relying on guidance."}),
        )?;
    }
    Ok(())
}
