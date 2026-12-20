//! Exercise store transitions with the production observation and proof paths.
use super::*;
use crate::disk_gate::{git_command, run_checks, snapshot_worktree};

pub(crate) fn init_repo(root: &Path) -> Result<()> {
    for args in [
        vec!["init", "--template="],
        vec![
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.org",
            "commit",
            "--allow-empty",
            "-m",
            "baseline",
        ],
    ] {
        let out = git_command()
            .current_dir(root)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", root.join("no-global-config"))
            .args(args)
            .output()?;
        ensure!(out.status.success(), "{out:?}");
    }
    Ok(())
}

pub(crate) fn revision(store: &StateStore, id: &str) -> Result<String> {
    Ok(snapshot_worktree(Path::new(&store.get_run(id)?.worktree_path))?.rev_id)
}

pub(crate) fn report(store: &StateStore, id: &str, tid: i64) -> Result<String> {
    let aid = 100 + store.list_outbox(id)?.len() as i64;
    store
        .schedule_action(id, 1, tid, ActionKind::WorkerTurn, Some(aid), None)?
        .context("worker")?;
    let (_, attempt) = store.dispatch_action(id, 1, aid, "worker", "offline", "s", "m", None)?;
    store.reconcile_action(id, 1, aid, Some(true), 0.0)?;
    let rev = revision(store, id)?;
    store.receive_delivery_and_schedule(
        id,
        1,
        aid,
        tid,
        DeliveryOutcome::WorkerExited,
        DeliveryOptions {
            attempt_id: Some(attempt.attempt_id),
            reported: true,
            rev: Some(&rev),
            exit_code: Some(0),
            ..Default::default()
        },
    )?;
    Ok(rev)
}

pub(crate) fn certify(
    store: &StateStore,
    id: &str,
    tid: i64,
    next: Option<(Option<i64>, ActionKind, Option<Value>)>,
) -> Result<Option<OutboxRecord>> {
    let run = store.get_run(id)?;
    let t = store.get_task(id, tid)?;
    let root = Path::new(&run.worktree_path);
    let (stable, _, disk) = crate::disk_gate::verify_two_stable_observations(root, Duration::ZERO)?;
    ensure!(stable, "unstable test fixture");
    let admission = store.verification_admission(&run, &t, &disk.rev_id)?;
    let results = run_checks(root, &admission.contract, Duration::from_secs(10))?;
    store.commit_checks(&t, run.owner_epoch, admission, results, next)
}
