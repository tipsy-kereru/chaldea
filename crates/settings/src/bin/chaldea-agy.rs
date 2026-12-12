//! Antigravity CLI starts hooks outside the workspace. Bind both reported
//! workspace fields to the single root selected by the trusted launcher.
use anyhow::{bail, ensure, Context, Result};
use chaldea_settings::hooks::{emit, Event};
use chaldea_settings::session::{Identity, Subject};
use chaldea_settings::Roots;
use serde::Deserialize;
use serde_json::json;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Input {
    hook_event_name: String,
    conversation_id: String,
    root_conversation_id: String,
    cwd: PathBuf,
    workspace_paths: Vec<PathBuf>,
    last_user_input: Option<String>,
    invocation_num: Option<u64>,
    initial_num_steps: Option<u64>,
    termination_reason: Option<String>,
    fully_idle: Option<bool>,
    continuation_active: Option<bool>,
    error: Option<String>,
}

fn uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
        })
        && s != "00000000-0000-0000-0000-000000000000"
}

fn run() -> Result<()> {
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
            && matches!(input.workspace_paths.as_slice(), [path] if path.as_os_str() == worktree.as_os_str()),
        "wrong workspace"
    );
    ensure!(
        uuid(&input.conversation_id) && uuid(&input.root_conversation_id),
        "unknown identity"
    );
    let child = input.conversation_id != input.root_conversation_id;
    let prompt = input.last_user_input.as_deref().unwrap_or_default();
    let step;
    let event = match input.hook_event_name.as_str() {
        "SessionStart" => Event::Start,
        "PreInvocation" => {
            let invocation = input.invocation_num.context("missing invocation")?;
            let initial = input.initial_num_steps.context("missing step")?;
            if !child && invocation == 0 && prompt == "/compact" {
                step = initial.to_string();
                Event::PrepareCompact(&step)
            } else {
                let text = prompt.trim_start();
                Event::Submit {
                    explicit: text.strip_prefix('/').unwrap_or(text).starts_with("chal:"),
                }
            }
        }
        "Stop" if child => return Ok(()),
        "Stop" => Event::FinishCompact {
            confirmed: prompt == "/compact"
                && input.termination_reason.as_deref() == Some("TERMINAL_CUSTOM_HOOK")
                && input.fully_idle == Some(true)
                && input.continuation_active == Some(false)
                && input.error.as_deref() == Some(""),
        },
        _ => bail!("unsupported event"),
    };
    let identity = Identity {
        project: project.clone(),
        worktree: worktree.to_owned(),
        harness: "agy".into(),
        profile: profile.clone(),
        native_session: input.root_conversation_id,
        branch: "native".into(),
        subject: if child {
            Subject::Child(input.conversation_id)
        } else {
            Subject::Conversation
        },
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
        if child { Event::Child } else { event },
        |context, _| {
            let output = json!({"injectSteps":[{"systemMessage":{"systemMessage":context}}]});
            let mut stdout = io::stdout().lock();
            serde_json::to_writer(&mut stdout, &output)?;
            stdout.flush()?;
            Ok(())
        },
    )
}

fn main() -> Result<()> {
    if std::env::var_os("CHALDEA_MANAGED_TURN").as_deref() == Some(std::ffi::OsStr::new("1")) {
        io::copy(&mut io::stdin().take(1024 * 1024 + 1), &mut io::sink())?;
        return Ok(());
    }
    if run().is_err() {
        bail!("Chaldea guidance unavailable. Check the trusted workspace, identity, settings and emission journal before relying on it.");
    }
    Ok(())
}
