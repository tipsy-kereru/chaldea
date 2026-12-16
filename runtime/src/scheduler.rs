//! Task/action ID breaks ties within each priority; the store enforces
//! budget, epoch and writer exclusivity again under the SQLite write lock.
use crate::models::{ActionKind, OutboxRecord, OutboxStatus, RunStatus, TaskRecord, TaskStatus};
use crate::store::{ready_for_kind, StateStore};
use anyhow::Result;
use serde_json::json;
use std::collections::{HashMap, HashSet};

#[derive(Debug)]
pub struct Scheduler<'a> {
    pub store: &'a StateStore,
}

fn held(actions: &[OutboxRecord]) -> HashSet<i64> {
    actions
        .iter()
        .filter(|a| {
            matches!(
                a.status,
                OutboxStatus::DispatchedUnknown | OutboxStatus::ReconcileHold
            )
        })
        .map(|a| a.task_id)
        .collect()
}

pub(crate) enum Selection {
    Runnable(TaskRecord, ActionKind, Option<OutboxRecord>),
    Limited(&'static str),
    Idle,
}

impl<'a> Scheduler<'a> {
    pub fn new(store: &'a StateStore) -> Self {
        Self { store }
    }

    pub fn held_task_ids(&self, run_id: &str) -> Result<HashSet<i64>> {
        Ok(held(&self.store.list_outbox(run_id)?))
    }

    fn waiting(&self, id: &str) -> Result<HashSet<i64>> {
        Ok(self
            .store
            .waits(id)?
            .iter()
            .filter_map(|w| w["task_id"].as_i64())
            .collect())
    }

    fn eligible(
        &self,
        run_id: &str,
        status: TaskStatus,
        exclude_pending: Option<ActionKind>,
    ) -> Result<Vec<TaskRecord>> {
        let run = self.store.get_run(run_id)?;
        if run.status != RunStatus::Active
            || (exclude_pending == Some(ActionKind::WorkerTurn)
                && run.active_writer_attempt_id.is_some())
        {
            return Ok(Vec::new());
        }
        let mut tasks = self.store.list_tasks(run_id)?;
        let done: HashSet<_> = tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Done)
            .map(|t| t.task_id)
            .collect();
        let actions = self.store.list_outbox(run_id)?;
        let mut excluded = held(&actions);
        excluded.extend(self.waiting(run_id)?);
        if let Some(kind) = exclude_pending {
            excluded.extend(
                actions
                    .iter()
                    .filter(|a| a.kind == kind && a.status == OutboxStatus::Prepared)
                    .map(|a| a.task_id),
            );
        }
        tasks.retain(|t| {
            t.status == status
                && !excluded.contains(&t.task_id)
                && (status != TaskStatus::Verified || t.pass_rev.is_none())
                && t.depends_on.iter().all(|dep| done.contains(dep))
        });
        if status == TaskStatus::Ready {
            // Finish a reported candidate before another edit can invalidate it.
            tasks.sort_unstable_by_key(|t| {
                let rank = if t.pre_block_status.as_deref() == Some("verification") {
                    0
                } else if t.consecutive_failures > 0 || t.review_round > 0 {
                    1
                } else {
                    2
                };
                (rank, t.task_id)
            });
        }
        Ok(tasks)
    }

    pub fn list_ready_tasks(&self, run_id: &str) -> Result<Vec<TaskRecord>> {
        self.eligible(run_id, TaskStatus::Ready, None)
    }

    pub fn pick_next_ready_task(&self, run_id: &str) -> Result<Option<TaskRecord>> {
        Ok(self.list_ready_tasks(run_id)?.into_iter().next())
    }

    pub fn list_verified_tasks_needing_review(&self, run_id: &str) -> Result<Vec<TaskRecord>> {
        self.eligible(run_id, TaskStatus::Verified, Some(ActionKind::ReviewerTurn))
    }

    pub fn pick_next_verified_task(&self, run_id: &str) -> Result<Option<TaskRecord>> {
        Ok(self
            .list_verified_tasks_needing_review(run_id)?
            .into_iter()
            .next())
    }

    pub fn list_prepared_actions(&self, run_id: &str) -> Result<Vec<OutboxRecord>> {
        let tasks: HashMap<_, _> = self
            .store
            .list_tasks(run_id)?
            .into_iter()
            .map(|t| (t.task_id, t.status))
            .collect();
        let mut actions = self.store.list_outbox(run_id)?;
        let mut excluded = held(&actions);
        excluded.extend(self.waiting(run_id)?);
        actions.retain(|a| {
            a.status == OutboxStatus::Prepared
                && !excluded.contains(&a.task_id)
                && tasks
                    .get(&a.task_id)
                    .is_some_and(|&status| ready_for_kind(status, a.kind))
        });
        Ok(actions)
    }

    /// A retry cap excludes repeats, not independent first attempts or unpaid verification.
    pub(crate) fn select(&self, run: &crate::models::RunRecord) -> Result<Selection> {
        let id = &run.run_id;
        let mut skipped = Selection::Idle;
        let mut admit = |task: &TaskRecord, kind| -> Result<bool> {
            if kind == ActionKind::WorkerTurn
                && task.pre_block_status.as_deref() == Some("verification")
            {
                return Ok(true);
            }
            let role = if kind == ActionKind::ReviewerTurn {
                "reviewer"
            } else {
                "worker"
            };
            if let Some(reason) = self.store.limit_reason(id, Some((task.task_id, role)))? {
                skipped = Selection::Limited(reason);
                return Ok(false);
            }
            Ok(true)
        };
        for action in self.list_prepared_actions(id)? {
            let task = self.store.get_task(id, action.task_id)?;
            if admit(&task, action.kind)? {
                return Ok(Selection::Runnable(task, action.kind, Some(action)));
            }
        }
        if run.status == RunStatus::Active && run.active_writer_attempt_id.is_none() {
            for (status, kind) in [
                (TaskStatus::Verified, ActionKind::ReviewerTurn),
                (TaskStatus::Ready, ActionKind::WorkerTurn),
            ] {
                for task in self.eligible(id, status, Some(kind))? {
                    if admit(&task, kind)? {
                        return Ok(Selection::Runnable(task, kind, None));
                    }
                }
            }
        }
        Ok(skipped)
    }

    pub fn list_unknown_actions(&self, run_id: &str) -> Result<Vec<OutboxRecord>> {
        let mut actions = self.store.list_outbox(run_id)?;
        actions.retain(|a| a.status == OutboxStatus::DispatchedUnknown);
        Ok(actions)
    }

    pub fn list_held_actions(&self, run_id: &str) -> Result<Vec<OutboxRecord>> {
        let mut actions = self.store.list_outbox(run_id)?;
        actions.retain(|a| a.status == OutboxStatus::ReconcileHold);
        Ok(actions)
    }

    pub fn schedule_next_independent_worker(
        &self,
        run_id: &str,
        epoch: i64,
    ) -> Result<Option<OutboxRecord>> {
        let candidates = self.eligible(run_id, TaskStatus::Ready, Some(ActionKind::WorkerTurn))?;
        for task in candidates {
            if task.pre_block_status.as_deref() == Some("verification") {
                return Ok(None);
            }
            if let Some(action) = self.store.schedule_action(
                run_id,
                epoch,
                task.task_id,
                ActionKind::WorkerTurn,
                None,
                Some(json!({"title":task.title})),
            )? {
                return Ok(Some(action));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decisions::{build_decision_summary, format_decision_table};
    use crate::models::{DeliveryOptions, DeliveryOutcome, TaskSpec};
    use std::fs;
    use tempfile::{tempdir, TempDir};

    const ID: &str = "run-indep";

    fn fixture() -> Result<(TempDir, StateStore)> {
        let tmp = tempdir()?;
        let repo = tmp.path().join("repo");
        fs::create_dir(&repo)?;
        let store = StateStore::new(&tmp.path().join("state"), &[&repo])?;
        let tasks = ["Needs extra perm", "Independent task", "Depends on task 1"]
            .into_iter()
            .enumerate()
            .map(|(i, title)| TaskSpec {
                task_id: i as i64 + 1,
                title: title.into(),
                spec: format!("edit {i}"),
                allowed_paths: vec![format!("src/{i}.rs")],
                dod_commands: vec![],
                depends_on: if i == 2 { vec![1] } else { vec![] },
            })
            .collect::<Vec<_>>();
        store.create_run(ID, &repo, &repo, "base0", &tasks, 6, 5.0, "mgr-1", None)?;
        Ok((tmp, store))
    }

    #[test]
    fn one_decision_per_task_does_not_block_independent_progress() -> Result<()> {
        let (_tmp, store) = fixture()?;
        let scheduler = Scheduler::new(&store);
        let a = scheduler.schedule_next_independent_worker(ID, 1)?.unwrap();
        assert_eq!(a.task_id, 1);
        let (_, w1) =
            store.dispatch_action(ID, 1, a.action_id, "worker", "claude", "sonnet", "m", None)?;
        for (did, reason) in [(1, "Outside allowed_paths"), (2, "Duplicate notice")] {
            store.receive_delivery_and_schedule(ID,1,did,1,DeliveryOutcome::PermissionDenied,DeliveryOptions {
                attempt_id:Some(w1.attempt_id),
                permission_request:Some(json!({"role":"worker","requested_permission":"write","target":"infra/deploy.yaml","reason":reason})),
                ..Default::default()
            })?;
        }
        let open = store.list_decisions(ID, true)?;
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].task_id, 1);
        assert_eq!(open[0].reason, "Outside allowed_paths");
        assert_eq!(
            scheduler
                .list_ready_tasks(ID)?
                .iter()
                .map(|t| t.task_id)
                .collect::<Vec<_>>(),
            [2]
        );
        let b = scheduler.schedule_next_independent_worker(ID, 1)?.unwrap();
        assert_eq!(b.task_id, 2);
        assert!(scheduler.schedule_next_independent_worker(ID, 1)?.is_none());
        let (_, w2) =
            store.dispatch_action(ID, 1, b.action_id, "worker", "claude", "sonnet", "m", None)?;
        store.receive_delivery_and_schedule(
            ID,
            1,
            3,
            2,
            DeliveryOutcome::WorkerExited,
            DeliveryOptions {
                attempt_id: Some(w2.attempt_id),
                rev: Some("rev-2"),
                reported: true,
                ..Default::default()
            },
        )?;
        store.receive_delivery_and_schedule(
            ID,
            1,
            4,
            2,
            DeliveryOutcome::DiskVerified,
            DeliveryOptions {
                rev: Some("rev-2"),
                next_action: Some((None, ActionKind::ReviewerTurn, None)),
                ..Default::default()
            },
        )?;
        store.receive_delivery_and_schedule(
            ID,
            1,
            5,
            2,
            DeliveryOutcome::ReviewerPass,
            DeliveryOptions {
                rev: Some("rev-2"),
                ..Default::default()
            },
        )?;
        store.complete_task(ID, 1, 2)?;
        assert_eq!(store.get_task(ID, 2)?.status, TaskStatus::Done);
        assert_eq!(store.get_task(ID, 1)?.status, TaskStatus::BlockedDecision);
        let summary = build_decision_summary(&store, ID)?;
        assert_eq!(summary["open_decisions"].as_array().unwrap().len(), 1);
        assert_eq!(
            summary["completed_tasks"],
            json!([{"task_id":2,"title":"Independent task"}])
        );
        assert_eq!(format_decision_table(&summary),concat!(
            "Run: run-indep | status=active | epoch=1\nPending decisions: 1\n",
            "  - [decision #1] task 1 (Needs extra perm) | requester=worker | permission=write ",
            "| target=infra/deploy.yaml | reason=Outside allowed_paths\nIndependent tasks continuing: 3:ready"));
        store.resolve_decision(ID, 1, open[0].decision_id, true, "Granted scope")?;
        assert_eq!(store.get_task(ID, 1)?.status, TaskStatus::Ready);
        assert!(store.list_decisions(ID, true)?.is_empty());
        assert!(format_decision_table(&build_decision_summary(&store, ID)?)
            .contains("Pending decisions: 0"));
        Ok(())
    }

    #[test]
    fn replanning_prioritizes_repairs_but_keeps_dependencies_and_stops() -> Result<()> {
        let (_tmp, store) = fixture()?;
        let next = || -> Result<i64> {
            match Scheduler::new(&store).select(&store.get_run(ID)?)? {
                Selection::Runnable(task, ActionKind::WorkerTurn, None) => Ok(task.task_id),
                _ => anyhow::bail!("expected fresh worker action"),
            }
        };
        assert_eq!(next()?, 1);
        store.record_check_failure(ID, 1, 3, "dependent")?;
        assert_eq!(next()?, 1);
        for expected in [2, 2, 1] {
            store.record_check_failure(ID, 1, 2, "compiler")?;
            assert_eq!(next()?, expected);
        }
        Ok(())
    }

    #[test]
    fn identical_check_failures_escalate_different_signature_resets_count() -> Result<()> {
        let (_tmp, store) = fixture()?;
        for (sig, count) in [
            ("sig-A", 1),
            ("sig-A", 2),
            ("sig-B", 1),
            ("sig-B", 2),
            ("sig-B", 3),
        ] {
            assert_eq!(
                store.record_check_failure(ID, 1, 1, sig)?,
                (count, count == 3)
            );
        }
        assert_eq!(store.get_task(ID, 1)?.status, TaskStatus::BlockedDecision);
        let open = store.list_decisions(ID, true)?;
        assert_eq!(open.len(), 1);
        store.resolve_decision(ID, 1, open[0].decision_id, true, "new scope")?;
        let task = store.get_task(ID, 1)?;
        assert_eq!(task.status, TaskStatus::Ready);
        assert_eq!(task.consecutive_failures, 0);
        assert_eq!(task.last_failure_sig, None);
        Ok(())
    }

    #[test]
    fn verified_review_queue_excludes_pending_unknown_and_held_turns() -> Result<()> {
        let (_tmp, store) = fixture()?;
        let scheduler = Scheduler::new(&store);
        store.receive_delivery_and_schedule(
            ID,
            1,
            1,
            1,
            DeliveryOutcome::DiskVerified,
            DeliveryOptions {
                rev: Some("rev"),
                ..Default::default()
            },
        )?;
        assert_eq!(scheduler.pick_next_verified_task(ID)?.unwrap().task_id, 1);
        let act = store
            .schedule_action(ID, 1, 1, ActionKind::ReviewerTurn, None, None)?
            .unwrap();
        assert!(scheduler.pick_next_verified_task(ID)?.is_none());
        assert_eq!(scheduler.list_prepared_actions(ID)?, [act.clone()]);
        store.dispatch_action(ID, 1, act.action_id, "reviewer", "codex", "m", "h", None)?;
        assert!(scheduler.list_prepared_actions(ID)?.is_empty());
        assert!(scheduler.pick_next_verified_task(ID)?.is_none());
        assert_eq!(
            scheduler.list_unknown_actions(ID)?[0].action_id,
            act.action_id
        );
        store.reconcile_action(ID, 1, act.action_id, None, 0.0)?;
        assert_eq!(scheduler.list_held_actions(ID)?[0].action_id, act.action_id);
        assert!(scheduler.pick_next_verified_task(ID)?.is_none());
        assert_eq!(scheduler.pick_next_ready_task(ID)?.unwrap().task_id, 2);
        store.cancel_run(ID)?;
        assert!(scheduler.pick_next_ready_task(ID)?.is_none());
        Ok(())
    }

    #[test]
    fn denial_after_rate_limit_restores_verified_only_for_safe_retry() -> Result<()> {
        let (_tmp, store) = fixture()?;
        let deliver = |did, outcome, options| {
            store.receive_delivery_and_schedule(ID, 1, did, 1, outcome, options)
        };
        deliver(
            1,
            DeliveryOutcome::DiskVerified,
            DeliveryOptions {
                rev: Some("rev"),
                ..Default::default()
            },
        )?;
        deliver(
            2,
            DeliveryOutcome::RateLimited,
            DeliveryOptions {
                attempt_id: Some(0),
                role: "reviewer",
                ..Default::default()
            },
        )?;
        assert!(store.get_task(ID, 1)?.reviewer_fallback_active);
        let deny = |did, permission| {
            deliver(
                did,
                DeliveryOutcome::PermissionDenied,
                DeliveryOptions {
                    attempt_id: Some(0),
                    role: "reviewer",
                    permission_request: Some(json!({"requested_permission":permission})),
                    ..Default::default()
                },
            )
        };
        deny(3, "rate_limit_recovery")?;
        deny(4, "rate_limit_recovery")?;
        store.resolve_decision(
            ID,
            1,
            store.list_decisions(ID, true)?[0].decision_id,
            true,
            "retry",
        )?;
        let t = store.get_task(ID, 1)?;
        assert_eq!(t.status, TaskStatus::Verified);
        assert!(!t.reviewer_fallback_active);
        assert_eq!(t.verified_rev.as_deref(), Some("rev"));
        deny(5, "read_only_violation")?;
        store.resolve_decision(
            ID,
            1,
            store.list_decisions(ID, true)?[0].decision_id,
            true,
            "reverify",
        )?;
        let t = store.get_task(ID, 1)?;
        assert_eq!(t.status, TaskStatus::Ready);
        assert_eq!(t.verified_rev, None);
        Ok(())
    }
}
