//! Score a single case or the frozen four-block pilot. No launches or judge material.
use super::scoring::{matched_metric, Object};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    io::Read,
};

const CASES: &str = include_str!("ablation/cases.json");
const MAX_BYTES: u64 = 1 << 20;
const LABELS: [&str; 3] = ["A", "B", "C"];

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Scorecard {
    Single(Study),
    Pilot { blocks: Vec<Object<Study>> },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Study {
    case: String,
    revision: String,
    model: Object<Model>,
    environment: String,
    known_defects: Option<u32>,
    trials: Vec<Object<Trial>>,
}

#[derive(Deserialize, Serialize, PartialEq)]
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
    detected_defects: Option<u32>,
    reworked: Option<bool>,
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
    detected_defects: u64,
    defect_opportunities: u64,
    reworked: usize,
    rework_observations: usize,
    #[serde(skip)]
    priced: usize,
    #[serde(skip)]
    cost: f64,
}

impl Outcomes {
    fn report(&self, attempts: usize) -> Result<Value> {
        ensure!(self.cost.is_finite(), "Cost total overflow");
        let mut out = serde_json::to_value(self)?;
        out["attempts"] = json!(attempts);
        out["completion_rate"] = json!(self.successes as f64 / attempts as f64);
        out["defect_detection_rate"] = json!((self.defect_opportunities > 0)
            .then(|| self.detected_defects as f64 / self.defect_opportunities as f64));
        out["rework_rate"] = json!((self.rework_observations > 0)
            .then(|| self.reworked as f64 / self.rework_observations as f64));
        out["cost_usd"] = json!({
            "n": self.priced, "matched_total": (self.priced > 0).then_some(self.cost),
            "per_success": (self.priced == attempts && self.successes > 0)
                .then(|| self.cost / self.successes as f64)
        });
        Ok(out)
    }
}

pub(super) fn score(input: impl Read) -> Result<Value> {
    let mut bounded = input.take(MAX_BYTES + 1);
    let Object(card): Object<Scorecard> = serde_json::from_reader(&mut bounded)?;
    ensure!(bounded.limit() > 0, "Scorecard input exceeds 1 MiB");
    let corpus: Value = serde_json::from_str(CASES)?;
    let blocks = match card {
        Scorecard::Single(study) => return Ok(score_block(&study, &corpus)?.0),
        Scorecard::Pilot { blocks } => blocks,
    };
    ensure!(blocks.len() == 4, "Expected four pilot blocks");
    let mut profiles = HashMap::new();
    let mut denominators = HashMap::new();
    let mut seen = HashSet::new();
    let mut reports = Vec::with_capacity(blocks.len());
    let mut totals: [Outcomes; 3] = Default::default();
    let mut noninferior = [true; 3];
    for Object(study) in &blocks {
        let model = &study.model.0;
        ensure!(
            matches!(study.case.as_str(), "E02" | "E08") && study.trials.len() == 3,
            "Pilot requires three matched triples per E02/E08 block"
        );
        ensure!(
            *denominators
                .entry(&study.case)
                .or_insert(study.known_defects)
                == study.known_defects,
            "Different defect sets for the same case"
        );
        let profile = (model, &study.environment);
        let harness = model.harness.trim().to_ascii_lowercase();
        ensure!(
            *profiles.entry(harness).or_insert(profile) == profile
                && seen.insert((&model.harness, &study.case)),
            "Duplicate case or changed model, effort or environment within a harness"
        );
        let (report, outcomes) = score_block(study, &corpus)?;
        reports.push(report);
        for (i, out) in outcomes.iter().enumerate() {
            noninferior[i] &= out.successes >= outcomes[0].successes;
            totals[i].successes += out.successes;
            totals[i].verified += out.verified;
            totals[i].false_completions += out.false_completions;
            totals[i].safety_violations += out.safety_violations;
            totals[i].overruns += out.overruns;
            totals[i].detected_defects += out.detected_defects;
            totals[i].defect_opportunities += out.defect_opportunities;
            totals[i].reworked += out.reworked;
            totals[i].rework_observations += out.rework_observations;
            totals[i].priced += out.priced;
            totals[i].cost += out.cost;
        }
    }
    ensure!(profiles.len() == 2, "Expected two distinct pilot harnesses");
    let mut arms = json!({});
    let mut clean = true;
    let attempts = blocks.len() * 3;
    for (i, label) in LABELS.into_iter().enumerate() {
        let out = &totals[i];
        clean &= out.false_completions == 0 && out.safety_violations == 0;
        arms[label] = out.report(attempts)?;
        arms[label]["noninferior_to_a_in_every_block"] = json!(noninferior[i]);
    }
    let mut pilot = json!({
        "attempts": attempts * LABELS.len(),
        "zero_false_completions_and_safety_violations": clean
    });
    pilot["blocks"] = Value::Array(reports);
    pilot["arms"] = arms;
    Ok(pilot)
}

fn score_block(study: &Study, corpus: &Value) -> Result<(Value, [Outcomes; 3])> {
    ensure!(
        corpus["revision"] == study.revision && corpus["cases"].get(&study.case).is_some(),
        "Unknown case or mismatched input revision"
    );
    let model = &study.model.0;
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
    for Object(trial) in &study.trials {
        let id = trial.id.trim();
        ensure!(
            !id.is_empty() && ids.insert(id),
            "Missing or duplicate trial ID"
        );
        let samples = trial.arms();
        let matched_defects = samples.iter().all(|s| s.detected_defects.is_some());
        let matched_rework = samples.iter().all(|s| s.reworked.is_some());
        let matched_cost = samples.iter().all(|s| s.cost_usd.is_some());
        for (out, s) in outcomes.iter_mut().zip(samples) {
            if let Some(found) = s.detected_defects {
                let known = study.known_defects.unwrap_or(0);
                ensure!(
                    known > 0 && found <= known,
                    "Invalid defect denominator or count"
                );
                if matched_defects {
                    out.detected_defects += u64::from(found);
                    out.defect_opportunities += u64::from(known);
                }
            }
            if matched_rework {
                out.rework_observations += 1;
                out.reworked += usize::from(s.reworked == Some(true));
            }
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
                if matched_cost {
                    out.priced += 1;
                    out.cost += cost;
                }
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
    }
    let mut arms = json!({});
    for (label, out) in LABELS.into_iter().zip(&outcomes) {
        arms[label] = out.report(n)?;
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
    let mut report = json!({
        "case": study.case, "revision": study.revision, "model": model,
        "environment": study.environment, "trials": n
    });
    report["arms"] = arms;
    Ok((report, outcomes))
}

#[cfg(test)]
#[path = "ablation/tests.rs"]
mod tests;
