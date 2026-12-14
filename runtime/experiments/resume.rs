//! Score one fixed interruption point. No harness, transcript or worktree access.
use anyhow::{ensure, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::HashSet, io::Read};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Benchmark {
    case: String,
    cut: String,
    trials: Vec<Trial>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "UPPERCASE")]
struct Trial {
    #[serde(rename = "id")]
    id: String,
    a: Sample,
    b: Sample,
    c: Sample,
    d: Sample,
}

impl Trial {
    fn arms(&self) -> [&Sample; 4] {
        [&self.a, &self.b, &self.c, &self.d]
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    success: bool,
    tokens: Option<u64>,
    duplicate_probes: Option<u64>,
    rereads: Option<u64>,
    repeated_failures: Option<u64>,
    first_ms: Option<u64>,
}

fn distribution(values: &mut [u64]) -> Value {
    if values.is_empty() {
        return Value::Null;
    }
    values.sort_unstable();
    let n = values.len();
    let median = (values[(n - 1) / 2] as f64 + values[n / 2] as f64) / 2.0;
    json!({"n": n, "min": values[0], "median": median, "max": values[n - 1]})
}

pub fn score(input: impl Read) -> Result<Value> {
    let data: Benchmark = serde_json::from_reader(input)?;
    ensure!(
        !data.case.trim().is_empty() && !data.cut.trim().is_empty() && !data.trials.is_empty(),
        "Provide a case, cut and at least one paired trial"
    );
    let mut ids = HashSet::new();
    let mut successes = [0usize; 4];
    for trial in &data.trials {
        let id = trial.id.trim();
        ensure!(
            !id.is_empty() && ids.insert(id),
            "Missing or duplicate trial ID"
        );
        for (count, arm) in successes.iter_mut().zip(trial.arms()) {
            *count += usize::from(arm.success);
        }
    }
    let mut arms = json!({});
    let labels = ["A", "B", "C", "D"];
    for (label, count) in labels.into_iter().zip(successes) {
        arms[label] = json!({"successes": count});
    }
    // Missing telemetry excludes the entire quartet for this metric, not the failed run.
    let mut metric = |name: &str, get: fn(&Sample) -> Option<u64>| {
        let mut columns: [Vec<u64>; 4] = Default::default();
        for trial in &data.trials {
            if let [Some(a), Some(b), Some(c), Some(d)] = trial.arms().map(get) {
                for (column, value) in columns.iter_mut().zip([a, b, c, d]) {
                    column.push(value);
                }
            }
        }
        for (label, column) in labels.into_iter().zip(&mut columns) {
            arms[label][name] = distribution(column);
        }
    };
    metric("tokens", |s| s.tokens);
    metric("duplicate_probes", |s| s.duplicate_probes);
    metric("rereads", |s| s.rereads);
    metric("repeated_failures", |s| s.repeated_failures);
    metric("first_ms", |s| s.first_ms);
    Ok(json!({"case": data.case, "cut": data.cut, "trials": data.trials.len(), "arms": arms}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_failed_costs_and_excludes_only_unpaired_measurements() -> Result<()> {
        let input = br#"{"case":"bug","cut":"rev:step","trials":[
            {"id":"1","A":{"success":true,"tokens":8,"first_ms":0},"B":{"success":true,"tokens":3,"first_ms":1},"C":{"success":false,"tokens":17,"first_ms":2},"D":{"success":true,"tokens":5,"first_ms":3}},
            {"id":"2","A":{"success":true,"tokens":5,"first_ms":100},"B":{"success":false,"tokens":4},"C":{"success":true,"tokens":1},"D":{"success":true,"tokens":7}}
        ]}"#;
        let result = score(&input[..])?;
        let arms = &result["arms"];
        assert_eq!(result["trials"], 2);
        assert_eq!(arms["C"]["successes"], 1);
        assert_eq!(
            arms["C"]["tokens"],
            json!({"n":2,"min":1,"median":9.0,"max":17})
        );
        assert_eq!(arms["A"]["tokens"]["median"], 6.5);
        assert_eq!(arms["A"]["first_ms"]["n"], 1);
        assert_eq!(arms["A"]["first_ms"]["max"], 0);
        assert_eq!(arms["D"]["rereads"], Value::Null);
        Ok(())
    }

    #[test]
    fn rejects_duplicate_trials_and_missing_conditions() {
        let sample = json!({"success":true});
        let trial = json!({"id":"1","A":sample,"B":sample,"C":sample,"D":sample});
        let mut input = json!({"case":"bug","cut":"rev:step","trials":[trial,trial]});
        assert!(score(input.to_string().as_bytes()).is_err());
        input["trials"] = json!([trial]);
        input["trials"][0].as_object_mut().unwrap().remove("C");
        assert!(score(input.to_string().as_bytes()).is_err());
    }
}
