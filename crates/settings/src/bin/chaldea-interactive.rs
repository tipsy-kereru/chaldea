//! Single request from the trusted, standalone TUI extension. No file writes.
use anyhow::{ensure, Result};
use chaldea_settings::controls::{Capability, Host, Role};
use chaldea_settings::session::{Identity, Session, Subject};
use chaldea_settings::{Roots, WriteAccess};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{self, Read};
use std::path::PathBuf;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    project: String,
    worktree: PathBuf,
    global: PathBuf,
    host: PathBuf,
    harness: String,
    profile: String,
    session: String,
    branch: String,
    leaf: String,
    checkpoint: Option<String>,
    command: Option<String>,
    explicit: bool,
    #[serde(default)]
    editable: bool,
    confirmed_reset: Option<Value>,
}

#[derive(Deserialize)]
struct Origin {
    identity: Identity,
    last_event: u64,
}

fn handle(req: Request) -> Result<Value> {
    ensure!(
        matches!(req.harness.as_str(), "omp" | "pi"),
        "unsupported host"
    );
    let roots = Roots {
        global: &req.global,
        project: Some(&req.worktree),
        host: &req.host,
    };
    let identity = Identity {
        project: req.project,
        worktree: req.worktree.clone(),
        harness: req.harness.clone(),
        profile: req.profile,
        native_session: req.session.clone(),
        branch: req.branch.clone(),
        subject: Subject::Conversation,
    };
    let (mut session, last_event) = match req.checkpoint {
        Some(bytes) => {
            let origin: Origin = serde_json::from_str(&bytes)?;
            // A copied fork may differ only by native session ID. Validate the
            // complete original before allowing a clean start for the new ID.
            let copied = origin.identity.native_session != req.session;
            let original = Identity {
                native_session: origin.identity.native_session,
                ..identity.clone()
            };
            let restored = Session::restore(original, bytes.as_bytes())?;
            if copied {
                (Session::start(identity)?, 0)
            } else {
                (restored, origin.last_event)
            }
        }
        None => (Session::start(identity)?, 0),
    };
    let Some(line) = req.command else {
        return session.interactive_view(roots, req.explicit);
    };
    let host = Host {
        harness: &req.harness,
        adapter: Capability::Interactive,
        role: Role::Unassigned,
        run: None,
        last_delivery: None,
        enforcement: None,
        conflicts: &[],
        user_event: last_event.checked_add(1).filter(|_| req.editable),
    };
    let result = session.invoke(roots, &host, &line, |preview| {
        if preview["scope"] != "session" || req.confirmed_reset.is_none() {
            return Ok(None);
        }
        ensure!(req.confirmed_reset.as_ref() == Some(preview), "stale reset");
        Ok(Some(WriteAccess {
            authorized_control: true,
            reviewer: false,
            trusted_target: true,
            confirmed: true,
            coordinated_writers: false,
        }))
    })?;
    let mut response = json!({"result": result, "version": env!("CARGO_PKG_VERSION")});
    if response["result"]["applied"] == true {
        if req.branch != req.leaf {
            session = session.fork(req.session, req.leaf)?;
        }
        response["checkpoint"] = Value::String(String::from_utf8(session.checkpoint()?)?);
    }
    Ok(response)
}

fn main() -> Result<()> {
    const LIMIT: u64 = 256 * 1024;
    let mut input = Vec::new();
    io::stdin().take(LIMIT + 1).read_to_end(&mut input)?;
    ensure!(input.len() as u64 <= LIMIT, "request too large");
    serde_json::to_writer(io::stdout(), &handle(serde_json::from_slice(&input)?)?)?;
    Ok(())
}
