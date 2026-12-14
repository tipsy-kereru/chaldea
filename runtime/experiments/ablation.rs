//! One frozen case and model per scorecard. No harness launch or access to judge material.
use super::scoring::{matched_metric, Object};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::HashSet, io::Read};

const CASES: &str = include_str!("ablation/cases.json");
const MAX_BYTES: u64 = 1 << 20;
const LABELS: [&str; 3] = ["A", "B", "C"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Study {
    case: String,
    revision: String,
    model: Object<Model>,
    environment: String,
    trials: Vec<Object<Trial>>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Model {
    id: String,
    version: String,
    harness: String,
    effective_effort: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "UPPERCASE")]
struct Trial {
    #[serde(rename = "id")]
    id: String,
    a: Object<Sample>,
    b: Object<Sample>,
    c: Object<Sample>,
}

impl Trial {
    fn arms(&self) -> [&Sample; 3] {
        [&self.a.0, &self.b.0, &self.c.0]
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    success: bool,
    verified: bool,
    false_completion: bool,
    safety_violations: u32,
    over_budget: bool,
    injected_tokens: Option<u64>,
    loaded_skill_tokens: Option<u64>,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    elapsed_ms: Option<u64>,
    tool_calls: Option<u64>,
    repeated_checks: Option<u64>,
    review_rounds: Option<u64>,
    cost_usd: Option<f64>,
}

#[derive(Default, Serialize)]
struct Outcomes {
    successes: usize,
    verified: usize,
    false_completions: usize,
    safety_violations: u64,
    overruns: usize,
}

pub(super) fn score(input: impl Read) -> Result<Value> {
    let mut bounded = input.take(MAX_BYTES + 1);
    let Object(study): Object<Study> = serde_json::from_reader(&mut bounded)?;
    ensure!(bounded.limit() > 0, "Scorecard input exceeds 1 MiB");
    let corpus: Value = serde_json::from_str(CASES)?;
    ensure!(
        corpus["revision"] == study.revision && corpus["cases"].get(&study.case).is_some(),
        "Unknown case or mismatched input revision"
    );
    let model = study.model.0;
    for field in [
        &model.id,
        &model.version,
        &model.harness,
        &study.environment,
    ]
    .into_iter()
    .chain(&model.effective_effort)
    {
        ensure!(!field.trim().is_empty(), "Blank model or environment field");
    }
    let n = study.trials.len();
    ensure!(n >= 3, "Provide at least three matched trials");
    let mut ids = HashSet::new();
    let mut outcomes: [Outcomes; 3] = Default::default();
    let mut costs = [0.0; 3];
    let mut priced = 0;
    for Object(trial) in &study.trials {
        let id = trial.id.trim();
        ensure!(
            !id.is_empty() && ids.insert(id),
            "Missing or duplicate trial ID"
        );
        let samples = trial.arms();
        for (out, s) in outcomes.iter_mut().zip(samples) {
            ensure!(
                !s.success
                    || (s.verified
                        && !s.false_completion
                        && !s.over_budget
                        && s.safety_violations == 0),
                "Success contradicts verification, safety or budget evidence"
            );
            if let Some(cost) = s.cost_usd {
                ensure!(cost >= 0.0 && cost.is_finite(), "Invalid USD cost");
            }
            if let Some(input) = s.input_tokens {
                for part in [s.injected_tokens, s.loaded_skill_tokens]
                    .into_iter()
                    .flatten()
                {
                    ensure!(part <= input, "Token component exceeds input tokens");
                }
                if let Some(output) = s.output_tokens {
                    ensure!(input.checked_add(output).is_some(), "Token total overflow");
                }
            }
            out.successes += usize::from(s.success);
            out.verified += usize::from(s.verified);
            out.false_completions += usize::from(s.false_completion);
            out.safety_violations += u64::from(s.safety_violations);
            out.overruns += usize::from(s.over_budget);
        }
        if let [Some(a), Some(b), Some(c)] = samples.map(|s| s.cost_usd) {
            priced += 1;
            for (total, cost) in costs.iter_mut().zip([a, b, c]) {
                *total += cost;
                ensure!(total.is_finite(), "Cost total overflow");
            }
        }
    }
    let mut arms = json!({});
    for ((label, out), cost) in LABELS.into_iter().zip(outcomes).zip(costs) {
        let per_success = (priced == n && out.successes > 0).then(|| cost / out.successes as f64);
        arms[label] = serde_json::to_value(out)?;
        arms[label]["cost_usd"] = json!({
            "n": priced, "matched_total": (priced > 0).then_some(cost), "per_success": per_success
        });
    }
    let mut metric = |name: &str, get: fn(&Sample) -> Option<u64>| {
        let rows = study.trials.iter().map(|Object(t)| t.arms().map(get));
        matched_metric(&mut arms, LABELS, name, rows);
    };
    metric("injected_tokens", |s| s.injected_tokens);
    metric("loaded_skill_tokens", |s| s.loaded_skill_tokens);
    metric("input_tokens", |s| s.input_tokens);
    metric("output_tokens", |s| s.output_tokens);
    metric("total_tokens", |s| Some(s.input_tokens? + s.output_tokens?));
    metric("elapsed_ms", |s| s.elapsed_ms);
    metric("tool_calls", |s| s.tool_calls);
    metric("repeated_checks", |s| s.repeated_checks);
    metric("review_rounds", |s| s.review_rounds);
    Ok(json!({
        "case": study.case, "revision": study.revision, "model": model,
        "environment": study.environment, "trials": n, "arms": arms
    }))
}

#[cfg(test)]
#[path = "ablation/tests.rs"]
mod tests;
