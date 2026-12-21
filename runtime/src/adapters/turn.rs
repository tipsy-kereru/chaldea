use super::{
    agy::{build_agy_command, build_agy_stdin_message, parse_agy_stream_json},
    child::OwnedChild,
    claude::{build_claude_command, parse_claude_stream_json},
    codex::{build_codex_command, parse_codex_jsonl},
    omp::parse_omp_jsonl,
    omp_command::command as omp_command,
    resolve_binary,
    stream::{limit, permission_target},
    Captured, Execution, Harness, ProcessStarted, Supervision, TurnRequest, TurnResult,
    WritePolicy,
};
use crate::models::TaskRecord;
use anyhow::{anyhow, Result};
use serde_json::json;
use std::{path::Path, time::Duration};

pub fn build_role_prompt(
    task: &TaskRecord,
    role: &str,
    shell_disabled_for_reviewer: bool,
) -> String {
    let allowed = task.allowed_paths.join(", ");
    let dods = task
        .dod_commands
        .iter()
        .map(|cmd| cmd.join(" "))
        .collect::<Vec<_>>()
        .join("; ");
    let allowed = if allowed.is_empty() {
        "(none)"
    } else {
        &allowed
    };
    let dods = if dods.is_empty() { "(none)" } else { &dods };
    let (id, title, spec) = (task.task_id, &task.title, &task.spec);
    if role == "reviewer" {
        let guidance = if shell_disabled_for_reviewer {
            "Do NOT modify any file and do NOT run shell/terminal commands (disabled in read-only review). Use ONLY read-only file/search tools to inspect files directly."
        } else {
            "Do NOT modify any file, commit, push, or run state-changing commands. Use read-only inspection only to review the worktree diff and files."
        };
        let revision = task.verified_rev.as_deref().unwrap_or("None");
        return format!("You are the independent READ-ONLY Chaldea reviewer for task {id}: {title}.\n\
            {guidance}\n\
            Review the current worktree revision independently. Use objective evidence, not worker notes.\n\
            Spec: {spec}\n\
            Allowed paths: {allowed}\n\
            Deterministic DoD checks already verified at this revision: {dods}\n\
            Verified revision: {revision}\n\
            Only for CONDITIONAL PASS or REQUEST CHANGES, put up to 12 plain-text finding lines immediately before the verdict, one per finding: FINDING <F1..F999> <correctness|security|tests|scope|performance|docs> <relative_path>:<positive_line>\n\
            Your FINAL non-empty line MUST be exactly one of: VERDICT: PASS or VERDICT: CONDITIONAL PASS or VERDICT: REQUEST CHANGES (plain text, no backticks or trailing punctuation).");
    }
    format!(
        "You are the Chaldea worker for task {id}: {title}.\n\
        Goal: {spec}\n\
        Allowed paths ONLY (D025 — edits outside are rejected): {allowed}\n\
        Mandatory DoD commands: {dods}\n\
        Do NOT commit, push, merge, or modify files outside allowed paths.\n\
        Save edits, verify with permitted tools, and report a summary. The manager runs required checks.\n\
        If blocked, stop instead of guessing. End on its own line with BLOCKED: CONTEXT GAP for missing evidence or BLOCKED: AMBIGUOUS for an unclear specification.\n\
        For long investigations, repeated failures or handoff, keep concise knowledge in the approved report or response only: confirmed_facts, rejected_hypotheses with counterevidence, failed_attempts with evidence references, open_questions, next_probe. Omit empty fields, secrets, transcripts and private reasoning."
    )
}

fn launch(
    kind: Harness,
    binary: Option<&str>,
    approval: &str,
    seconds: f64,
    request: TurnRequest<'_>,
    guard: Option<Supervision<'_>>,
    omp: Option<(&str, &Path)>,
) -> Result<(OwnedChild, String, Duration, WritePolicy)> {
    let TurnRequest {
        run,
        task,
        role,
        model,
        effort,
        resume_session_id: sid,
        ..
    } = request;
    let worktree = Path::new(&run.worktree_path);
    let policy = kind.write_policy(role, approval, worktree, &task.allowed_paths)?;
    anyhow::ensure!(
        role == request.attempt.role
            && matches!(
                (role, request.action.kind),
                ("worker", crate::models::ActionKind::WorkerTurn)
                    | ("reviewer", crate::models::ActionKind::ReviewerTurn)
            ),
        "Role differs from reserved action"
    );
    // Reduce the tool profile, never the assignment or its evidence requirements.
    let tool_role = if policy == WritePolicy::ReadOnly {
        "reviewer"
    } else {
        role
    };
    let bin = resolve_binary(kind.name(), binary)
        .ok_or_else(|| anyhow!("{} binary not found on PATH", kind.name()))?;
    let mut prompt = build_role_prompt(task, role, kind != Harness::Codex);
    if let Some(assignment) = request.assignment {
        prompt.insert_str(0, assignment);
    }
    if role == "worker" {
        if policy == WritePolicy::ReadOnly {
            prompt.push_str("\nRead-only assignment: do not modify any file.");
        }
        if matches!(kind, Harness::Claude | Harness::Omp) {
            prompt.push_str("\nUse only the supplied file tools. The manager executes DoD after your report; do not claim you ran commands.");
        }
    }
    let mut timeout = seconds;
    let cmd = match kind {
        Harness::Claude => {
            let remaining = (run.budget_max_usd > 0.0).then_some(run.budget_max_usd - run.cost_usd);
            build_claude_command(
                &bin,
                tool_role,
                model,
                approval,
                remaining,
                sid,
                &task.allowed_paths,
            )?
        }
        Harness::Codex => build_codex_command(&bin, worktree, tool_role, model, sid, effort)?,
        Harness::Omp => {
            let (sid, dir) = omp.unwrap();
            omp_command(&bin, request, approval, seconds, sid, dir)?
        }
        Harness::Agy => {
            prompt = build_agy_stdin_message(&prompt)?;
            timeout += (seconds * 0.2).clamp(0.5, 30.0);
            build_agy_command(&bin, tool_role, model, effort, approval, sid, seconds)?
        }
    };
    let timeout = Duration::try_from_secs_f64(timeout)?;
    let spawn = || OwnedChild::spawn(&cmd[0], &cmd[1..], worktree);
    let child = match guard {
        Some(guard) => {
            guard
                .store
                .launch(request.attempt, run.owner_epoch, guard.permit, || {
                    let child = spawn()?;
                    let pid = child.pid;
                    let marker = child.marker.clone();
                    Ok((child, Some(pid), marker))
                })?
        }
        None => spawn()?,
    };
    Ok((child, prompt, timeout, policy))
}

pub(super) fn execute(
    kind: Harness,
    binary: Option<&str>,
    approval: &str,
    check_auth: bool,
    seconds: f64,
    request: TurnRequest<'_>,
    started: Option<&mut ProcessStarted<'_>>,
    guard: Option<Supervision<'_>>,
) -> Result<TurnResult> {
    let store = guard.map(|g| g.store);
    let run = request.run;
    if run.budget_max_usd > 0.0 && run.cost_usd >= run.budget_max_usd {
        return Ok(TurnResult {
            status: "budget_exceeded".into(),
            summary: "USD budget already exhausted".into(),
            ..TurnResult::default()
        });
    }
    let name = match kind {
        Harness::Claude => "Claude",
        Harness::Codex => "Codex",
        Harness::Agy => "agy",
        Harness::Omp => "OMP",
    };
    let omp_session = (kind == Harness::Omp).then(|| {
        request
            .resume_session_id
            .map(str::to_owned)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string())
    });
    let scratch;
    let omp = if let Some(id) = omp_session.as_deref() {
        anyhow::ensure!(
            approval == "auto"
                && request.role == request.attempt.role
                && request.attempt.harness == "omp"
                && request.run.run_id == request.attempt.run_id
                && request.task.task_id == request.attempt.task_id,
            "OMP requires an explicitly approved matching role"
        );
        let check = super::preflight::probe(
            kind,
            request.role,
            kind.writable(request.role, approval, &request.task.allowed_paths),
            Path::new(&run.worktree_path),
            binary,
            check_auth,
            super::preflight::default_runner,
        );
        anyhow::ensure!(check.ok && check.supports_unattended, "{}", check.reason);
        let dir = if let Some(manager) = store {
            manager.state_dir.as_path()
        } else {
            anyhow::ensure!(
                request.resume_session_id.is_none(),
                "OMP resume requires supervised state"
            );
            scratch = tempfile::tempdir()?;
            scratch.path()
        };
        Some((id, dir))
    } else {
        None
    };
    let window = match store {
        Some(manager) if request.role == "worker" => {
            super::child::WorkerWindow::new(manager, request)?
        }
        _ => None,
    };
    let seconds = window
        .as_ref()
        .map_or(seconds, |w| w.maximum.as_secs_f64().ceil());
    let (mut child, input, timeout, write_policy) =
        match launch(kind, binary, approval, seconds, request, guard, omp) {
            Ok(launch) => launch,
            Err(err) if store.is_some() => return Err(err),
            Err(err) => {
                return Ok(TurnResult {
                    status: "failed".into(),
                    summary: limit(&format!("{name} pre-spawn failure: {err}"), 400).into(),
                    ..TurnResult::default()
                })
            }
        };
    let output = child.communicate(
        Some(input),
        timeout,
        started,
        store.map(|s| (s, request)),
        window,
    );
    let mut result = TurnResult {
        pid: Some(child.pid),
        ..TurnResult::default()
    };
    let output = match output {
        Err(error) if error.is::<super::child::WorkerTimeout>() => {
            result.status = "worker_timeout".into();
            Some(error.downcast::<super::child::WorkerTimeout>()?.0)
        }
        Err(error) if error.is::<super::child::IncompletePrompt>() => {
            result.pid_start_time = child.marker.clone();
            result.status = "unknown".into();
            result.summary = error.to_string();
            return Ok(result);
        }
        other => other?,
    };
    let Some(Captured {
        code,
        stdout,
        stderr,
    }) = output
    else {
        // Keep the original marker available to the guard during cleanup.
        result.pid_start_time = child.marker.clone();
        result.status = "unknown".into();
        result.summary = if kind == Harness::Agy {
            "agy process timed out; terminated and outcome held as unknown".into()
        } else {
            format!("{name} process timed out; outcome unknown")
        };
        return Ok(result);
    };
    let parsed = match kind {
        Harness::Claude => parse_claude_stream_json(&stdout, &stderr, code),
        Harness::Codex => parse_codex_jsonl(&stdout, &stderr, code),
        Harness::Agy => parse_agy_stream_json(&stdout, &stderr, code),
        Harness::Omp if result.status == "worker_timeout" => {
            super::omp::interrupted(&stdout, omp_session.as_deref().unwrap())
        }
        Harness::Omp => parse_omp_jsonl(&stdout, &stderr, code, omp_session.as_deref().unwrap()),
    };
    result.pid_start_time = child.marker.take();
    result.exit_code = Some(code);
    result.session_id = parsed.session_id;
    result.input_tokens = parsed.input_tokens;
    result.output_tokens = parsed.output_tokens;
    result.observed_cost_usd = parsed.observed_cost_usd;
    result.cost_complete = parsed.cost_complete;
    result.execution = Some(Execution {
        write_policy,
        log: parsed.log,
    });
    result.cost_usd = parsed.cost_usd;
    if result.status == "worker_timeout" {
        // Usage and session identity survive shutdown; content and verdicts never do.
        return Ok(result);
    }
    if kind != Harness::Omp {
        result.raw_output = stdout;
    }
    let role = request.role;
    if let Some(first) = parsed.permission_denials.first() {
        let tool = first["tool_name"].as_str();
        let (target, reason) = if kind == Harness::Claude {
            let target = first
                .get("tool_input")
                .map(permission_target)
                .unwrap_or_else(|| "{}".into());
            (
                target,
                "Denied under non-interactive --permission-prompts none",
            )
        } else {
            let target = first["target"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("task:{}", request.task.task_id));
            (
                target,
                first["reason"]
                    .as_str()
                    .unwrap_or("Denied under agy --settings permissions"),
            )
        };
        result.status = "permission_denied".into();
        result.permission_request = Some(
            json!({"role": role, "requested_permission": tool.unwrap_or("tool_access"), "target": target, "reason": reason}),
        );
        result.summary = format!("Permission denied: {}", tool.unwrap_or("unknown"));
    } else if parsed.permission_denied {
        let errors = parsed.errors.join("; ");
        let reason = if !errors.is_empty() {
            &errors
        } else if !stderr.is_empty() {
            &stderr
        } else {
            "Codex sandbox denied action"
        };
        result.status = "permission_denied".into();
        result.permission_request = Some(
            json!({"role": role, "requested_permission": "sandbox_elevation", "target": run.worktree_path, "reason": limit(reason, 300)}),
        );
        result.summary = format!("{name} sandbox denied action");
    } else if parsed.rate_limited {
        result.status = "rate_limit".into();
        result.rate_limit_reset = parsed.rate_limit_reset;
        result.summary = format!("{name} reported usage/rate limit");
    } else if parsed.is_error {
        result.status = "failed".into();
        if kind == Harness::Omp {
            result.summary = format!("OMP did not produce a trusted completed turn (exit {code})");
            return Ok(result);
        }
        let errors = if kind == Harness::Codex {
            parsed.errors.join("; ")
        } else {
            String::new()
        };
        result.summary = [errors.as_str(), &stderr, &parsed.text]
            .into_iter()
            .find(|s| !s.is_empty())
            .map(|reason| limit(reason, 400).into())
            .unwrap_or_else(|| format!("{name} failed without a response"));
    } else if role == "reviewer" && parsed.verdict.is_none() {
        result.status = "failed".into();
        result.summary = format!("{name} omitted a valid final reviewer verdict");
    } else {
        let status = if role == "worker" {
            match parsed
                .text
                .rsplit(crate::rework::BREAKS)
                .map(str::trim)
                .find(|s| !s.is_empty())
            {
                Some("BLOCKED: CONTEXT GAP") => "context_gap",
                Some("BLOCKED: AMBIGUOUS") => "ambiguous",
                _ => "completed",
            }
        } else {
            "completed"
        };
        result.status = status.into();
        result.reported = role == "worker" && status == "completed";
        if role == "reviewer" {
            if parsed.verdict.as_deref() != Some("pass") {
                result.findings = crate::rework::parse(&parsed.text);
            }
            result.verdict = parsed.verdict;
        }
        result.summary = limit(&parsed.text, 400).into();
    }
    Ok(result)
}
