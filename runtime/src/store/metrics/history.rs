//! Project observations are opt-in. Nothing in this module selects a launch binding.
use super::{RunRecord, StateStore};
use crate::store::has_table;
use anyhow::Result;
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};
use std::collections::BTreeMap;

impl StateStore {
    pub fn project_insights(&self, anchor: &RunRecord) -> Result<Value> {
        self.check_paths()?;
        let mut db = Connection::open_with_flags(
            &self.db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        let conn = db.transaction()?;
        let runs: i64 = conn.query_row(
            "SELECT COUNT(*) FROM runs WHERE repo_root=?1 HAVING MAX(run_id=?2)",
            (&anchor.repo_root, &anchor.run_id),
            |r| r.get(0),
        )?;
        // Never infer a missing receipt from legacy action payloads or the budget counter.
        let receipts = if has_table(&conn, "turn_receipts")? {
            "turn_receipts"
        } else {
            "(SELECT NULL run_id,NULL action_id,NULL usage WHERE 0)"
        };
        let plans = if has_table(&conn, "turn_plans")? {
            "turn_plans"
        } else {
            "(SELECT NULL run_id,NULL attempt_id,NULL plan WHERE 0)"
        };
        // Reduce both streams to one row per task before joining. In the filtered trace a
        // correction follows a submission iff no newer worker report (even false) intervenes.
        let mut stmt = conn.prepare(&format!(
            "WITH project AS (SELECT run_id,status FROM runs WHERE repo_root=?1),
            events AS (
                SELECT run_id,seq,ev,json_extract(event_json,'$.taskId') AS task_id,
                       json_extract(event_json,'$.reported') AS reported
                FROM trace_events JOIN project USING(run_id)
                WHERE ev IN ('receiveDelivery','checkFailed','reviewChanges')
            ), ordered AS (
                SELECT run_id,task_id,reported,
                       LEAD(ev) OVER (PARTITION BY run_id,task_id ORDER BY seq) AS next_event
                FROM events WHERE ev!='receiveDelivery' OR reported IS NOT NULL
            ), feedback AS (
                SELECT run_id,task_id,MAX(reported=1) AS submitted,
                       MAX(reported=1 AND next_event IN ('checkFailed','reviewChanges')) AS rework
                FROM ordered GROUP BY run_id,task_id
            ), turns AS (
                SELECT a.run_id,a.task_id,a.attempt_id,
                       CASE WHEN a.role='worker' THEN json_array(a.harness,a.model,a.effort) END AS worker,
                       a.status='exited' AND o.status IS 'confirmed' AS settled,
                       CASE WHEN json_valid(u.usage) THEN
                         CASE WHEN json_type(u.usage,'$.cost_usd') IN ('integer','real')
                              THEN CAST(json_extract(u.usage,'$.cost_usd') AS REAL) END END AS usd,
                       CASE WHEN json_valid(u.usage) THEN
                         COALESCE(json_type(u.usage,'$.cost_complete')='true',
                                  a.harness IN ('claude','codex','agy')) END AS full_price
                FROM project JOIN attempts a USING(run_id)
                LEFT JOIN outbox_actions o USING(run_id,task_id,attempt_id,action_id)
                LEFT JOIN {receipts} u ON u.run_id=o.run_id AND u.action_id=o.action_id
            ), work AS (
                SELECT run_id,task_id,MIN(attempt_id) FILTER (WHERE worker IS NOT NULL) AS first_worker,
                       CASE WHEN MIN(worker)=MAX(worker) THEN MIN(worker) END AS binding,
                       MIN(settled) AS settled,COUNT(*) AS attempts,
                       COUNT(*) FILTER (WHERE full_price AND usd BETWEEN 0 AND ?2) AS priced,
                       SUM(usd) FILTER (WHERE usd BETWEEN 0 AND ?2) AS cost
                FROM turns GROUP BY run_id,task_id
            ), samples AS (
                SELECT t.run_id,t.status='done' AS done,submitted,rework,attempts,priced,cost,binding,
                       settled AND (t.status IN ('done','rejected') OR r.status='cancelled')
                         AND (t.status!='done' OR submitted IS 1) AS complete,
                       CASE WHEN json_valid(p.plan) THEN json_extract(p.plan,'$.leaf') END AS leaf
                FROM project r JOIN tasks t USING(run_id)
                LEFT JOIN feedback USING(run_id,task_id) LEFT JOIN work USING(run_id,task_id)
                LEFT JOIN {plans} p ON p.run_id=t.run_id AND p.attempt_id=first_worker
            )
            SELECT CASE WHEN leaf IN ('implement','debug','refactor','optimize') THEN leaf
                        ELSE 'unknown' END AS category,binding,COUNT(DISTINCT run_id),
                   COUNT(*),SUM(done),SUM(IFNULL(submitted,0)),SUM(IFNULL(rework,0)),
                   SUM(IFNULL(attempts,0)),SUM(IFNULL(priced,0)),
                   SUM(cost),MIN(complete IS 1)
            FROM samples GROUP BY category,binding ORDER BY category,binding"
        ))?;
        let mut rows = stmt.query((&anchor.repo_root, f64::MAX))?;
        let mut total = Quality::default();
        let mut categories = BTreeMap::<String, Comparison>::new();
        while let Some(row) = rows.next()? {
            let quality = Quality {
                tasks: row.get(3)?,
                completed: row.get(4)?,
                submitted: row.get(5)?,
                rework: row.get(6)?,
                attempts: row.get(7)?,
                priced: row.get(8)?,
                cost: row.get(9)?,
            };
            total.include(&quality);
            let comparison = categories.entry(row.get(0)?).or_default();
            let Some(worker) = row.get_ref(1)?.as_str_or_null()?.and_then(binding) else {
                comparison.abstain = Some("mixed_or_unknown_worker");
                continue;
            };
            if !row.get::<_, bool>(10)? || quality.full_cost().is_none() {
                comparison.abstain = Some("incomplete_outcomes_or_prices");
            }
            if comparison.groups.len() == 8 {
                comparison.abstain = Some("too_many_bindings");
                continue;
            }
            comparison.groups.push(Group {
                worker,
                runs: row.get(2)?,
                quality,
            });
        }
        let recommendations: Vec<_> = categories
            .into_iter()
            .map(|(category, comparison)| comparison.advice(&category))
            .collect();
        Ok(json!({
            "runs": runs, "quality": total.metrics(), "advisory_only": true,
            "recommendations": recommendations,
        }))
    }
}

// Only known adapter identifiers and bounded model selectors can leave the store.
fn binding(raw: &str) -> Option<Value> {
    let [harness, model, effort]: [&str; 3] = serde_json::from_str(raw).ok()?;
    let valid = match harness {
        "omp" => {
            model.matches('/').count() == 1
                && crate::adapters::validate_omp_binding(model, effort).is_ok()
        }
        "codex" | "claude" | "agy" => {
            model.len() <= 200
                && model
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && model
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                && matches!(
                    effort,
                    "off" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
                )
        }
        _ => false,
    };
    valid.then(|| json!({"harness": harness, "model": model, "requested_effort": effort}))
}

#[derive(Default)]
struct Quality {
    tasks: i64,
    completed: i64,
    submitted: i64,
    rework: i64,
    attempts: i64,
    priced: i64,
    cost: Option<f64>,
}

fn rate(n: i64, d: i64) -> Option<f64> {
    (d > 0).then(|| n as f64 / d as f64)
}

impl Quality {
    fn include(&mut self, other: &Self) {
        self.tasks += other.tasks;
        self.completed += other.completed;
        self.submitted += other.submitted;
        self.rework += other.rework;
        self.attempts += other.attempts;
        self.priced += other.priced;
        if let Some(cost) = other.cost {
            *self.cost.get_or_insert(0.0) += cost;
        }
    }

    fn full_cost(&self) -> Option<f64> {
        self.cost
            .filter(|cost| self.priced == self.attempts && cost.is_finite())
    }

    fn per_success(&self) -> Option<f64> {
        let total = self.full_cost()?;
        (self.completed > 0).then(|| total / self.completed as f64)
    }

    fn metrics(&self) -> Value {
        json!({
            "tasks": self.tasks, "completed": self.completed,
            "completion_rate": rate(self.completed, self.tasks),
            "submitted": self.submitted, "rework_required": self.rework,
            "rework_rate": rate(self.rework, self.submitted), "defect_detection_rate": null,
            "attempts": self.attempts, "priced_attempts": self.priced,
            "cost_coverage": rate(self.priced, self.attempts),
            "observed_cost_usd": self.cost,
            "cost_usd": self.full_cost(), "cost_per_success_usd": self.per_success(),
        })
    }
}

struct Group {
    worker: Value,
    runs: i64,
    quality: Quality,
}

#[derive(Default)]
struct Comparison {
    groups: Vec<Group>,
    abstain: Option<&'static str>,
}

impl Comparison {
    fn advice(self, category: &str) -> Value {
        let abstain =
            |reason: &str| json!({"category":category,"action":"abstain","reason":reason});
        if category == "unknown" {
            return abstain("missing_task_category");
        }
        if let Some(reason) = self.abstain {
            return abstain(reason);
        }
        if self.groups.len() < 2 {
            return abstain("no_comparable_worker");
        }
        if self
            .groups
            .iter()
            .any(|g| g.runs < 2 || g.quality.tasks < 3 || g.quality.completed < 2)
        {
            return abstain("sparse_history");
        }
        // A lower observed price alone cannot justify worse completion or more corrections.
        let candidate = self.groups.iter().find(|candidate| {
            let a = &candidate.quality;
            let Some(price) = a.per_success() else {
                return false;
            };
            self.groups.iter().all(|other| {
                let b = &other.quality;
                candidate.worker == other.worker
                    || (b.per_success().is_some_and(|cost| {
                        // Abstain when rounding of either mean could cross the one-microdollar boundary.
                        let uncertainty = 8.0 * f64::EPSILON * cost.max(price);
                        cost - price > 0.000_001 + uncertainty
                    }) && rate(a.completed, a.tasks) >= rate(b.completed, b.tasks)
                        && rate(a.rework, a.submitted) <= rate(b.rework, b.submitted))
            })
        });
        let Some(candidate) = candidate else {
            return abstain("tie_or_quality_tradeoff");
        };
        let evidence: Vec<_> = self
            .groups
            .iter()
            .map(|g| json!({"worker": g.worker, "runs": g.runs, "quality": g.quality.metrics()}))
            .collect();
        json!({
            "category": category, "action": "evaluate_on_matched_tasks", "worker": candidate.worker,
            "reason": "lower_observed_cost_per_success_without_worse_completion_or_rework",
            "evidence": evidence,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::{RoleBinding, TurnResult};
    use crate::models::{ActionKind, DeliveryOptions, DeliveryOutcome, TaskSpec};
    use crate::store::testing;
    use crate::strategy::TurnPlan;
    use std::path::Path;

    fn create(store: &StateStore, root: &Path, id: &str) -> Result<RunRecord> {
        let task = TaskSpec {
            task_id: 1,
            title: "Add private feature".into(),
            spec: "private prompt".into(),
            allowed_paths: vec![],
            dod_commands: vec![],
            verification: None,
            depends_on: vec![],
        };
        store.create_run(
            id,
            root,
            root,
            "base",
            &[task],
            6,
            0.0,
            "private owner",
            None,
        )
    }

    fn priced(store: &StateStore, id: &str, action: i64, usd: f64) -> Result<()> {
        store.settle(
            id,
            1,
            action,
            Some(true),
            usd,
            Some(&TurnResult {
                observed_cost_usd: Some(usd),
                session_id: Some("private session".into()),
                ..Default::default()
            }),
        )?;
        Ok(())
    }

    #[test]
    fn equivalent_decimal_costs_do_not_choose_a_worker() {
        let group = |model: &str, cost| Group {
            worker: json!({"model":model}),
            runs: 3,
            quality: Quality {
                tasks: 3,
                completed: 2,
                submitted: 2,
                attempts: 4,
                priced: 4,
                cost: Some(cost),
                ..Default::default()
            },
        };
        let compare = |a, b| {
            Comparison {
                groups: vec![group("alpha", a), group("beta", b)],
                abstain: None,
            }
            .advice("implement")
        };
        for (a, b) in [
            (0.1 + 0.2, 0.30),
            (0.60, 0.600_001_999_998),
            (0.60, 0.600_002),
            (0.600_002, 0.60),
        ] {
            let advice = compare(a, b);
            assert_eq!(advice["action"], "abstain", "{a} vs {b}");
            assert_eq!(advice["reason"], "tie_or_quality_tradeoff");
        }
        let cheaper = compare(0.60, 0.600_002_000_002);
        assert_eq!(cheaper["action"], "evaluate_on_matched_tasks");
        assert_eq!(cheaper["worker"]["model"], "alpha");
    }

    #[test]
    fn omp_subtotals_are_observations_not_full_prices() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("repo");
        std::fs::create_dir(&root)?;
        let store = StateStore::new(&tmp.path().join("state"), &[&root])?;
        let id = "subtotal";
        let run = create(&store, &root, id)?;
        let action = store
            .schedule_action(id, 1, 1, ActionKind::WorkerTurn, None, None)?
            .unwrap();
        store.dispatch_action(
            id,
            1,
            action.action_id,
            "worker",
            "omp",
            "openai/gpt-5",
            "high",
            None,
        )?;
        store.settle(
            id,
            1,
            action.action_id,
            Some(true),
            0.25,
            Some(&TurnResult {
                observed_cost_usd: Some(0.25),
                cost_complete: Some(false),
                ..Default::default()
            }),
        )?;
        assert_eq!(store.get_run(id)?.cost_usd, 0.25);
        let check = |full: bool| -> Result<()> {
            let status = crate::orca_bridge::observe_run_snapshot(&store, id, false, None)?;
            let usage = &status["metrics"]["attempts"][0]["usage"];
            assert_eq!(usage["cost_usd"], 0.25);
            assert_eq!(usage["cost_complete"], full);
            let project = store.project_insights(&run)?;
            for q in [&status["metrics"]["quality"], &project["quality"]] {
                assert_eq!(q["observed_cost_usd"], 0.25);
                assert_eq!(q["priced_attempts"], i64::from(full));
                assert_eq!(q["cost_coverage"], if full { 1.0 } else { 0.0 });
                assert_eq!(q["cost_usd"], if full { json!(0.25) } else { Value::Null });
            }
            Ok(())
        };
        check(false)?;
        let conn = store.connect()?;
        conn.execute_batch("UPDATE turn_receipts SET usage=json_remove(usage,'$.cost_complete');")?;
        check(false)?;
        for marker in ["null", "1", "true"] {
            conn.execute(
                "UPDATE turn_receipts SET usage=json_set(usage,'$.cost_complete',json(?))",
                [marker],
            )?;
            check(marker == "true")?;
        }
        Ok(())
    }

    #[test]
    fn distinct_project_tasks_include_paid_failures_retries_and_review() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let repo = tmp.path().join("private-repo");
        let other = tmp.path().join("private-repo-other");
        std::fs::create_dir(&repo)?;
        std::fs::create_dir(&other)?;
        testing::init_repo(&repo)?;
        let rev = crate::disk_gate::snapshot_worktree(&repo)?.rev_id;
        let store = StateStore::new(&tmp.path().join("state"), &[&repo, &other])?;
        let foreign = create(&store, &other, "foreign")?;
        for (model, cost) in [("alpha", 1.0), ("beta", 2.0)] {
            let worker = RoleBinding {
                harness: "codex".into(),
                model: model.into(),
                effort: "high".into(),
            };
            for n in 1..=3 {
                let id = &format!("private-{model}-{n}");
                let run = create(&store, &repo, id)?;
                let failed = n == 3;
                let reports: &[bool] = match (failed, model) {
                    (false, _) => &[true],
                    (true, "beta") => &[true, false],
                    _ => &[false],
                };
                for &reported in reports {
                    let plan = TurnPlan::select(&store.get_task(id, 1)?, false);
                    let action = store
                        .schedule_action(id, 1, 1, ActionKind::WorkerTurn, None, None)?
                        .unwrap();
                    let ((_, attempt), ()) = store.reserve_action(
                        id,
                        1,
                        action.action_id,
                        "worker",
                        &worker,
                        None,
                        || Ok(()),
                    )?;
                    store.record_launch_baseline(&attempt, 1, &rev, &plan)?;
                    store.launch(&attempt, 1, &crate::resources::Permit::default(), || {
                        Ok(((), None, None))
                    })?;
                    priced(&store, id, action.action_id, cost)?;
                    store.receive_worker_exit(
                        id,
                        1,
                        1,
                        DeliveryOptions {
                            attempt_id: Some(attempt.attempt_id),
                            rev: Some(&rev),
                            reported,
                            ..Default::default()
                        },
                        failed.then_some("private failure"),
                    )?;
                }
                if failed {
                    store.cancel_run(id)?;
                    continue;
                }
                let review = testing::certify(
                    &store,
                    id,
                    1,
                    Some((None, ActionKind::ReviewerTurn, Some(json!({"rev":rev})))),
                )?
                .unwrap();
                let ((_, reviewer), ()) = store.reserve_action(
                    id,
                    1,
                    review.action_id,
                    "reviewer",
                    &RoleBinding {
                        harness: "claude".into(),
                        model: "judge".into(),
                        effort: "high".into(),
                    },
                    None,
                    || Ok(()),
                )?;
                let plan = TurnPlan::select(&store.get_task(id, 1)?, true);
                store.record_launch_baseline(&reviewer, 1, &rev, &plan)?;
                store.launch(&reviewer, 1, &crate::resources::Permit::default(), || {
                    Ok(((), None, None))
                })?;
                priced(&store, id, review.action_id, 0.5)?;
                store.deliver(
                    id,
                    1,
                    1,
                    DeliveryOutcome::ReviewerPass,
                    DeliveryOptions {
                        role: "reviewer",
                        attempt_id: Some(reviewer.attempt_id),
                        rev: Some(&rev),
                        ..Default::default()
                    },
                )?;
                store.complete_task(id, 1, 1)?;
                store.complete_run(id, 1)?;
                if model == "beta" && n == 1 {
                    let sparse = store.project_insights(&run)?;
                    assert_eq!(sparse["recommendations"][0]["reason"], "sparse_history");
                }
            }
        }
        let anchor = store.get_run("private-alpha-1")?;
        let report = store.project_insights(&anchor)?;
        assert_eq!(report["runs"], 6);
        let q = &report["quality"];
        assert_eq!(q["tasks"], 6);
        assert_eq!(q["completed"], 4);
        assert_eq!(q["submitted"], 5);
        assert_eq!(q["rework_required"], 1);
        assert_eq!(q["rework_rate"], 0.2);
        assert_eq!(q["attempts"], 11);
        assert_eq!(q["cost_coverage"], 1.0);
        assert_eq!(q["cost_usd"], 13.0);
        assert_eq!(q["cost_per_success_usd"], 3.25);
        assert!(q["defect_detection_rate"].is_null());
        let advice = &report["recommendations"][0];
        assert_eq!(advice["category"], "implement");
        assert_eq!(advice["action"], "evaluate_on_matched_tasks");
        assert_eq!(advice["worker"]["model"], "alpha");
        assert_eq!(
            advice["evidence"][1]["quality"]["cost_per_success_usd"],
            4.5
        );
        assert!(!report.to_string().contains("private"));
        assert_eq!(store.project_insights(&foreign)?["quality"]["tasks"], 1);
        let conn = store.connect()?;
        conn.execute_batch(
            "UPDATE attempts SET harness='omp' WHERE run_id='private-alpha-1' AND role='reviewer';",
        )?;
        let historical = store.project_insights(&anchor)?;
        assert_eq!(historical["quality"]["observed_cost_usd"], 13.0);
        assert_eq!(historical["quality"]["priced_attempts"], 10);
        assert!(historical["quality"]["cost_per_success_usd"].is_null());
        assert_eq!(
            historical["recommendations"][0]["reason"],
            "incomplete_outcomes_or_prices"
        );
        conn.execute_batch(
            "UPDATE attempts SET harness='claude' WHERE role='reviewer';
             UPDATE attempts SET model='fallback' WHERE run_id='private-beta-3' AND attempt_id=2;",
        )?;
        let mixed = store.project_insights(&anchor)?;
        assert_eq!(mixed["quality"], *q);
        assert_eq!(
            mixed["recommendations"][0]["reason"],
            "mixed_or_unknown_worker"
        );
        conn.execute_batch(
            "UPDATE attempts SET model='beta' WHERE model='fallback';
             UPDATE turn_receipts SET usage='{\"cost_usd\":true}' WHERE run_id='private-beta-3' AND action_id=1;",
        )?;
        let partial = store.project_insights(&anchor)?;
        assert_eq!(partial["quality"]["priced_attempts"], 10);
        assert_eq!(partial["quality"]["observed_cost_usd"], 11.0);
        assert!(partial["quality"]["cost_usd"].is_null());
        assert!(partial["quality"]["cost_per_success_usd"].is_null());
        assert_eq!(partial["recommendations"][0]["action"], "abstain");
        conn.execute_batch(
            r#"UPDATE turn_receipts SET usage='{"cost_usd":0}' WHERE run_id LIKE 'private-beta-%';"#,
        )?;
        let tradeoff = store.project_insights(&anchor)?;
        assert_eq!(tradeoff["quality"]["cost_usd"], 4.0);
        assert_eq!(
            tradeoff["recommendations"][0]["reason"],
            "tie_or_quality_tradeoff"
        );
        conn.execute_batch(
            r#"UPDATE turn_plans SET plan='{"leaf":"refactor"}' WHERE run_id LIKE 'private-beta-%';"#,
        )?;
        let separate = store.project_insights(&anchor)?;
        assert_eq!(separate["recommendations"][1]["category"], "refactor");
        for advice in separate["recommendations"].as_array().unwrap() {
            assert_eq!(advice["reason"], "no_comparable_worker");
        }
        Ok(())
    }

    #[test]
    fn legacy_payload_and_budget_never_supply_observations_or_create_tables() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("repo");
        std::fs::create_dir(&root)?;
        let store = StateStore::new(&tmp.path().join("state"), &[&root])?;
        let run = create(&store, &root, "legacy")?;
        let empty = store.project_insights(&run)?;
        assert!(empty["quality"]["cost_coverage"].is_null());
        let action = store
            .schedule_action("legacy", 1, 1, ActionKind::WorkerTurn, None, None)?
            .unwrap();
        store.dispatch_action(
            "legacy",
            1,
            action.action_id,
            "worker",
            "codex",
            "m",
            "high",
            None,
        )?;
        store.reconcile_action("legacy", 1, action.action_id, Some(true), 3.0)?;
        let conn = store.connect()?;
        conn.execute_batch(
            r#"UPDATE outbox_actions SET payload_json='{"usage":{"cost_usd":99},"leaf":"debug"}';"#,
        )?;
        let legacy = store.project_insights(&run)?;
        assert_eq!(legacy["quality"]["attempts"], 1);
        assert_eq!(legacy["quality"]["cost_coverage"], 0.0);
        assert!(legacy["quality"]["observed_cost_usd"].is_null());
        assert!(legacy["quality"]["cost_per_success_usd"].is_null());
        assert_eq!(
            legacy["recommendations"][0]["reason"],
            "missing_task_category"
        );
        assert!(!has_table(&conn, "turn_plans")? && !has_table(&conn, "turn_receipts")?);
        Ok(())
    }
}
