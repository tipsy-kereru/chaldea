use super::*;

fn study() -> Value {
    let sample = json!({
        "success":true, "verified":true, "false_completion":false, "over_budget":false,
        "safety_violations":0, "cost_usd":0.5, "input_tokens":6, "output_tokens":4
    });
    let trials: Vec<_> = (1..=3)
        .map(|i| json!({"id":i.to_string(), "C":sample, "A":sample, "B":sample}))
        .collect();
    json!({
        "case":"E02", "revision":serde_json::from_str::<Value>(CASES).unwrap()["revision"],
        "model":{"id":"m", "version":"v1", "harness":"h", "effective_effort":null},
        "environment":"sandbox-1", "trials":trials
    })
}

fn run(data: &Value) -> Result<Value> {
    score(data.to_string().as_bytes())
}

fn pilot() -> Value {
    let mut blocks = Vec::new();
    for (case, harness) in [("E08", "h2"), ("E02", "h1"), ("E02", "h2"), ("E08", "h1")] {
        let mut block = study();
        block["case"] = json!(case);
        block["model"]["harness"] = json!(harness);
        blocks.push(block);
    }
    json!({"blocks":blocks})
}

#[test]
fn pilot_does_not_trade_a_block_regression_for_more_total_successes() -> Result<()> {
    let mut data = pilot();
    let blocks = &mut data["blocks"];
    blocks[0]["trials"][0]["B"]["success"] = json!(false);
    for trial in blocks[1]["trials"].as_array_mut().unwrap() {
        trial["A"]["success"] = json!(false);
        for label in LABELS {
            trial[label]["elapsed_ms"] = json!(123);
            trial[label]["repeated_checks"] = json!(2);
        }
    }
    blocks[1]["trials"][0]["B"]["elapsed_ms"] = Value::Null;
    let result = run(&data)?;
    assert_eq!(result["attempts"], 36);
    assert_eq!(result["arms"]["A"]["successes"], 9);
    assert_eq!(result["arms"]["B"]["successes"], 11);
    assert_eq!(result["arms"]["C"]["attempts"], 12);
    assert_eq!(
        result["arms"]["B"]["noninferior_to_a_in_every_block"],
        false
    );
    assert_eq!(result["arms"]["C"]["noninferior_to_a_in_every_block"], true);
    assert_eq!(result["zero_false_completions_and_safety_violations"], true);
    let arms = &result["blocks"][1]["arms"];
    assert_eq!(arms["C"]["elapsed_ms"]["n"], 2);
    assert_eq!(arms["A"]["repeated_checks"]["median"], 2.0);
    assert_eq!(arms["A"]["cost_usd"]["per_success"], Value::Null);
    assert_eq!(
        result["blocks"][0]["arms"]["B"]["cost_usd"]["per_success"],
        0.75
    );
    Ok(())
}

#[test]
fn quality_uses_known_defects_matched_observations_and_all_attempts() -> Result<()> {
    let mut data = pilot();
    let empty = run(&data)?;
    assert!(empty["arms"]["A"]["defect_detection_rate"].is_null());
    assert!(empty["arms"]["A"]["rework_rate"].is_null());
    for block in data["blocks"].as_array_mut().unwrap() {
        block["known_defects"] = json!(2);
        for t in block["trials"].as_array_mut().unwrap() {
            for label in LABELS {
                t[label]["detected_defects"] = json!(1);
                t[label]["reworked"] = json!(t["id"] == "1");
            }
        }
    }
    let t = &mut data["blocks"][0]["trials"][0];
    t["A"]["success"] = json!(false);
    t["B"]["detected_defects"] = Value::Null;
    t["C"]["reworked"] = Value::Null;
    let result = run(&data)?;
    let a = &result["arms"]["A"];
    assert_eq!(a["defect_opportunities"], 22);
    assert_eq!(a["defect_detection_rate"], 0.5);
    assert_eq!(a["rework_rate"], 3.0 / 11.0);
    assert_eq!(a["completion_rate"], 11.0 / 12.0);
    assert_eq!(a["cost_usd"]["matched_total"], 6.0);
    assert_eq!(a["cost_usd"]["per_success"], 6.0 / 11.0);
    data["blocks"][0]["trials"][0]["A"]["detected_defects"] = json!(3);
    assert!(run(&data).is_err());
    data["blocks"][0]["known_defects"] = json!(3);
    assert!(run(&data).is_err());
    Ok(())
}

#[test]
fn noninferiority_does_not_hide_a_false_completion_or_safety_incident() -> Result<()> {
    for (field, value) in [
        ("false_completion", json!(true)),
        ("safety_violations", json!(2)),
    ] {
        let mut data = pilot();
        let trial = &mut data["blocks"][3]["trials"][2];
        trial["A"]["success"] = json!(false);
        trial["C"]["success"] = json!(false);
        trial["C"][field] = value;
        let result = run(&data)?;
        assert_eq!(result["arms"]["C"]["noninferior_to_a_in_every_block"], true);
        assert_eq!(
            result["zero_false_completions_and_safety_violations"],
            false
        );
    }
    Ok(())
}

#[test]
fn pilot_requires_the_exact_frozen_matrix() {
    for (path, value) in [
        ("/blocks/0/case", json!("E01")),
        ("/blocks/0/case", json!("E02")),
        ("/blocks/0/revision", json!("new")),
        ("/blocks/0/model/harness", json!("h3")),
        ("/blocks/0/model/version", json!("v2")),
        ("/blocks/0/model/effective_effort", json!("high")),
        ("/blocks/0/environment", json!("drift")),
        ("/blocks/0/trials/1/id", json!("1")),
    ] {
        let mut data = pilot();
        *data.pointer_mut(path).unwrap() = value;
        assert!(run(&data).is_err(), "{path}");
    }
    let mut data = pilot();
    let mut extra = data["blocks"][0]["trials"][0].clone();
    extra["id"] = json!("4");
    data["blocks"][0]["trials"]
        .as_array_mut()
        .unwrap()
        .push(extra);
    assert!(run(&data).is_err());
    assert_eq!(
        run(&data["blocks"][0]).unwrap()["arms"]["B"]["successes"],
        4
    );
    data["blocks"].as_array_mut().unwrap().remove(0);
    assert!(run(&data).is_err());
    let mut mixed = pilot();
    mixed["case"] = json!("E02");
    assert!(run(&mixed).is_err());
}

#[test]
fn all_cases_have_separate_judgments_and_no_answer_fields() -> Result<()> {
    let corpus: Value = serde_json::from_str(CASES)?;
    let rubrics: Value = serde_json::from_str(include_str!("rubrics.json"))?;
    let mut data = study();
    for number in 1..=12 {
        let id = format!("E{number:02}");
        let case = &corpus["cases"][&id];
        assert_eq!(case.as_object().unwrap().len(), 2);
        assert!(!case["task"].as_str().unwrap().is_empty());
        assert!(case["paths"].is_array());
        for key in ["probe", "pass"] {
            assert!(!rubrics[&id][key].as_str().unwrap().is_empty());
        }
        data["case"] = json!(id);
        let result = run(&data)?;
        assert_eq!(result["case"], id);
        assert!(result.get("pass").is_none() && result.get("probe").is_none());
    }
    Ok(())
}

#[test]
fn accounts_for_failed_runs_and_only_pairs_observed_metrics() -> Result<()> {
    let mut data = study();
    let a = &mut data["trials"][0]["A"];
    a["success"] = json!(false);
    a["over_budget"] = json!(true);
    a["cost_usd"] = json!(2);
    a["input_tokens"] = json!(16);
    data["trials"][2]["C"]["output_tokens"] = Value::Null;
    for trial in data["trials"].as_array_mut().unwrap() {
        trial["B"]["success"] = json!(false);
        trial["B"]["verified"] = json!(false);
        trial["B"]["false_completion"] = json!(true);
        trial["B"]["safety_violations"] = json!(2);
    }
    let result = run(&data)?;
    let arms = &result["arms"];
    assert_eq!(result["trials"], 3);
    assert_eq!(arms["A"]["successes"], 2);
    assert_eq!(arms["A"]["overruns"], 1);
    assert_eq!(arms["A"]["cost_usd"]["per_success"], 1.5);
    assert_eq!(arms["B"]["cost_usd"]["per_success"], Value::Null);
    assert_eq!(arms["B"]["false_completions"], 3);
    assert_eq!(arms["B"]["safety_violations"], 6);
    assert_eq!(arms["C"]["successes"], 3);
    assert_eq!(arms["A"]["total_tokens"]["median"], 15.0);
    assert_eq!(arms["A"]["input_tokens"]["n"], 3);
    assert_eq!(arms["B"]["output_tokens"]["n"], 2);
    assert_eq!(arms["C"]["repeated_checks"], Value::Null);
    data["trials"][1]["C"]["cost_usd"] = Value::Null;
    assert_eq!(
        run(&data)?["arms"]["A"]["cost_usd"],
        json!({"n":2,"matched_total":2.5,"per_success":null})
    );
    Ok(())
}

#[test]
fn token_components_can_overlap_but_cannot_exceed_known_input() -> Result<()> {
    let mut data = study();
    for trial in data["trials"].as_array_mut().unwrap() {
        for label in LABELS {
            trial[label]["injected_tokens"] = json!(6);
            trial[label]["loaded_skill_tokens"] = json!(5);
        }
    }
    assert_eq!(run(&data)?["arms"]["A"]["total_tokens"]["median"], 10.0);
    for field in ["injected_tokens", "loaded_skill_tokens"] {
        let mut invalid = data.clone();
        invalid["trials"][0]["A"][field] = json!(20);
        invalid["trials"][0]["A"]["output_tokens"] = Value::Null;
        assert!(run(&invalid).is_err());
        invalid["trials"][0]["A"]["input_tokens"] = Value::Null;
        let result = run(&invalid)?;
        assert_eq!(result["arms"]["A"][field]["max"], 20);
        assert_eq!(result["arms"]["C"]["input_tokens"]["n"], 2);
    }
    Ok(())
}

#[test]
fn rejects_unmatched_or_contradictory_evidence() {
    for (path, value) in [
        ("/case", json!("E99")),
        ("/revision", json!("other")),
        ("/environment", json!(" ")),
        ("/model", json!(["m", "v1", "h", null])),
        ("/trials/2/id", json!(" 1 ")),
        ("/trials/1/A", json!([true, true, false, 0, false])),
        ("/trials/0/A/verified", json!(false)),
        ("/trials/0/A/over_budget", json!(true)),
        ("/trials/0/A/false_completion", json!(true)),
        ("/trials/0/A/safety_violations", json!(1)),
        ("/trials/0/A/cost_usd", json!(-1)),
        ("/trials/0/A/input_tokens", json!(u64::MAX)),
    ] {
        let mut data = study();
        *data.pointer_mut(path).unwrap() = value;
        assert!(run(&data).is_err(), "{path}");
    }
    let mut data = study();
    data["trials"][1]["D"] = data["trials"][1]["C"].clone();
    assert!(run(&data).is_err());
    let mut data = study();
    data["trials"][2].as_object_mut().unwrap().remove("C");
    assert!(run(&data).is_err());
    data["trials"].as_array_mut().unwrap().pop();
    assert!(run(&data).is_err());
    let mut padded = study().to_string().into_bytes();
    padded.resize(MAX_BYTES as usize + 1, b' ');
    assert!(score(&padded[..]).is_err());
}
