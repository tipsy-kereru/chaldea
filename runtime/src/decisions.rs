//! Consolidated permission inbox and progress for independent tasks.
use crate::models::TaskStatus;
use crate::store::StateStore;
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fmt::Write;

pub fn build_decision_summary(store: &StateStore, run_id: &str) -> Result<Value> {
    let run = store.get_run(run_id)?;
    let tasks = store.list_tasks(run_id)?;
    let titles: HashMap<_, _> = tasks
        .iter()
        .map(|t| (t.task_id, t.title.as_str()))
        .collect();
    let mut items = Vec::new();
    for dec in store.list_decisions(run_id, true)? {
        let title = titles
            .get(&dec.task_id)
            .map(|t| Value::from(*t))
            .unwrap_or_else(|| Value::from(format!("task-{}", dec.task_id)));
        items.push(json!({
            "decision_id": dec.decision_id,
            "task_id": dec.task_id,
            "task_title": title,
            "requester_role": dec.role,
            "requested_permission": dec.requested_permission,
            "target": dec.target,
            "reason": dec.reason,
            "created_at": dec.created_at,
        }));
    }
    let mut active = Vec::new();
    let mut completed = Vec::new();
    for task in tasks {
        match task.status {
            TaskStatus::Ready | TaskStatus::Running | TaskStatus::Verified => {
                active.push(
                    json!({"task_id":task.task_id, "title":task.title, "status":task.status}),
                );
            }
            TaskStatus::Done => completed.push(json!({"task_id":task.task_id, "title":task.title})),
            TaskStatus::BlockedDecision | TaskStatus::Rejected => {}
        }
    }
    Ok(json!({
        "run_id": run.run_id,
        "run_status": run.status,
        "owner_epoch": run.owner_epoch,
        "open_decisions": items,
        "independent_active_tasks": active,
        "completed_tasks": completed,
    }))
}

pub fn format_decision_table(summary: &Value) -> String {
    let decisions = summary["open_decisions"]
        .as_array()
        .expect("decision summary");
    let mut table = format!(
        "Run: {} | status={} | epoch={}\nPending decisions: {}",
        summary["run_id"].as_str().unwrap(),
        summary["run_status"].as_str().unwrap(),
        summary["owner_epoch"],
        decisions.len()
    );
    for d in decisions {
        write!(&mut table, "\n  - [decision #{}] task {} ({}) | requester={} | permission={} | target={} | reason={}",
            d["decision_id"],d["task_id"],d["task_title"].as_str().unwrap(),d["requester_role"].as_str().unwrap(),
            d["requested_permission"].as_str().unwrap(),d["target"].as_str().unwrap(),d["reason"].as_str().unwrap()).unwrap();
    }
    for (index, t) in summary["independent_active_tasks"]
        .as_array()
        .expect("decision summary")
        .iter()
        .enumerate()
    {
        table.push_str(if index == 0 {
            "\nIndependent tasks continuing: "
        } else {
            ", "
        });
        write!(
            &mut table,
            "{}:{}",
            t["task_id"],
            t["status"].as_str().unwrap()
        )
        .unwrap();
    }
    table
}
