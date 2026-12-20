use anyhow::{ensure, Context, Result};
use chaldea_runtime::{
    disk_gate::valid_allowed_path, knowledge::Record, models::TaskSpec, store::RunLimits,
};
use chaldea_settings::handoff::Config;
use serde::de::{value::MapAccessDeserializer, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::collections::BTreeMap;
use std::{fmt, marker::PhantomData};

pub(super) struct Plan {
    pub key: String,
    pub head: String,
    pub worker_tier: String,
    pub budget_turns: i64,
    pub budget_usd: f64,
    pub limits: RunLimits,
    pub tasks: Vec<TaskSpec>,
    pub metric_tasks: Vec<i64>,
    pub knowledge: BTreeMap<i64, Vec<Record>>,
}

// Serde's derived struct decoder also accepts positional arrays. Require named fields.
struct Object<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Fields<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Fields<T> {
            type Value = Object<T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON object")
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(Object)
            }
        }
        d.deserialize_map(Fields(PhantomData))
    }
}

// Omitted limits are optional; explicit null must not silently remove a ceiling.
fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    kind: String,
    key: String,
    head: String,
    worker_tier: String,
    budget_turns: i64,
    budget_usd: f64,
    deadline: String,
    #[serde(default, deserialize_with = "present")]
    budget_active: Option<String>,
    #[serde(default, deserialize_with = "present")]
    worker_timeout: Option<String>,
    #[serde(default, deserialize_with = "present")]
    worker_max_time: Option<String>,
    #[serde(default, deserialize_with = "present")]
    budget_tokens: Option<i64>,
    #[serde(default, deserialize_with = "present")]
    budget_retries: Option<i64>,
    tasks: Vec<Object<Task>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Task {
    title: String,
    spec: String,
    allowed_paths: Vec<String>,
    #[serde(default)]
    dod_commands: Vec<Vec<String>>,
    #[serde(default, deserialize_with = "present")]
    verification: Option<Object<chaldea_runtime::verification::Contract>>,
    #[serde(default)]
    depends_on: Vec<i64>,
    #[serde(default)]
    optimize_on_miss: bool,
    #[serde(default)]
    knowledge: Vec<Object<Record>>,
}

impl Plan {
    pub(super) fn validate_handoff(&self, key: &str, host: &Config) -> Result<()> {
        ensure!(self.key == key, "Plan key differs from requested handoff");
        ensure!(
            self.budget_turns <= host.budget_turns
                && self.budget_usd <= host.budget_usd
                && self
                    .limits
                    .deadline_secs
                    .is_some_and(|n| n <= host.deadline_secs)
                && self
                    .limits
                    .retries
                    .is_some_and(|n| n <= host.budget_retries),
            "Plan exceeds host limits or lacks an explicit retry budget"
        );
        Ok(())
    }
}

pub(super) fn validate_key(key: &str) -> Result<()> {
    ensure!(
        (1..=128).contains(&key.len())
            && key.as_bytes()[0].is_ascii_alphanumeric()
            && key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
        "invalid workflow key"
    );
    Ok(())
}

pub(super) fn parse(bytes: &[u8]) -> Result<Plan> {
    let Object(mut input): Object<Input> = serde_json::from_slice(bytes)?;
    ensure!(input.kind == "execute", "expected an execute plan");
    let key = input.key;
    validate_key(&key)?;
    ensure!(
        matches!(input.head.len(), 40 | 64) && input.head.bytes().all(|b| b.is_ascii_hexdigit()),
        "expected a full Git head SHA"
    );
    input.head.make_ascii_lowercase();
    ensure!(
        matches!(input.worker_tier.as_str(), "light" | "standard" | "hard"),
        "invalid worker_tier"
    );
    ensure!(input.budget_turns > 0, "budget_turns must be positive");
    ensure!(
        input.budget_usd.is_finite() && input.budget_usd > 0.0,
        "budget_usd must be positive and finite"
    );
    ensure!(
        input.budget_tokens.is_none_or(|n| n > 0),
        "invalid budget_tokens"
    );
    ensure!(
        input.budget_retries.is_none_or(|n| n >= 0),
        "invalid budget_retries"
    );
    let seconds = |s: &str| crate::duration_seconds(s).map_err(anyhow::Error::msg);
    let limits = RunLimits {
        deadline_secs: Some(seconds(&input.deadline).context("invalid deadline")?),
        active_secs: input
            .budget_active
            .as_deref()
            .map(seconds)
            .transpose()
            .context("invalid budget_active")?,
        worker_timeout_secs: input
            .worker_timeout
            .as_deref()
            .map(seconds)
            .transpose()
            .context("invalid worker_timeout")?,
        worker_max_time_secs: input
            .worker_max_time
            .as_deref()
            .map(seconds)
            .transpose()
            .context("invalid worker_max_time")?,
        tokens: input.budget_tokens,
        retries: input.budget_retries,
    };
    limits.worker_window()?;

    ensure!(!input.tasks.is_empty(), "expected at least one task");
    let mut tasks = Vec::with_capacity(input.tasks.len());
    let mut metric_tasks = Vec::new();
    let mut knowledge = BTreeMap::new();
    for (index, Object(task)) in input.tasks.into_iter().enumerate() {
        let task_id = i64::try_from(index + 1)?;
        ensure!(
            [&task.title, &task.spec]
                .iter()
                .all(|s| !s.trim().is_empty() && !s.contains('\0')),
            "task {task_id}: expected title and spec"
        );
        ensure!(
            !task.allowed_paths.is_empty()
                && task.allowed_paths.iter().all(|p| valid_allowed_path(p)),
            "task {task_id}: invalid allowed_paths"
        );
        let explicit = task.verification.is_some();
        let mut contract = chaldea_runtime::verification::Contract::compile(
            task.verification.map(|Object(c)| c),
            &task.dod_commands,
        )?;
        ensure!(
            !contract.checks.is_empty(),
            "task {task_id}: invalid dod_commands"
        );
        ensure!(
            task.depends_on.iter().all(|id| (1..task_id).contains(id)),
            "task {task_id}: depends_on must reference earlier tasks"
        );
        if !task.knowledge.is_empty() {
            ensure!(
                task.knowledge.len() <= 8,
                "task {task_id}: too many knowledge records"
            );
            for Object(record) in &task.knowledge {
                record.validate()?;
            }
            knowledge.insert(
                task_id,
                task.knowledge.into_iter().map(|Object(r)| r).collect(),
            );
        }
        if task.optimize_on_miss {
            ensure!(
                contract.checks.len() >= 2 && input.budget_retries.is_some_and(|n| n > 0),
                "task {task_id}: optimization requires regression checks, a final target gate and a positive retry budget"
            );
            use chaldea_runtime::verification::CheckKind;
            let last = contract.checks.last_mut().unwrap();
            ensure!(
                last.kind == CheckKind::Metric || (!explicit && last.kind == CheckKind::Command),
                "Expected final metric gate"
            );
            last.kind = CheckKind::Metric;
            metric_tasks.push(task_id);
        }
        tasks.push(TaskSpec {
            task_id,
            title: task.title,
            spec: task.spec,
            allowed_paths: task.allowed_paths,
            dod_commands: contract.checks.iter().map(|c| c.argv.clone()).collect(),
            verification: Some(contract),
            depends_on: task.depends_on,
        });
    }
    Ok(Plan {
        key,
        head: input.head,
        worker_tier: input.worker_tier,
        budget_turns: input.budget_turns,
        budget_usd: input.budget_usd,
        limits,
        tasks,
        metric_tasks,
        knowledge,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    #[test]
    fn optimization_needs_explicit_budget_and_separate_regression() {
        let mut p = plan();
        let parse_plan = |p: &Value| parse(&serde_json::to_vec(p).unwrap());
        p["tasks"][0]["optimize_on_miss"] = json!(true);
        assert!(parse_plan(&p).is_err());
        p["budget_retries"] = json!(2);
        assert!(parse_plan(&p).is_err());
        p["tasks"][0]["dod_commands"] = json!([["test"], ["metric"]]);
        assert_eq!(parse_plan(&p).unwrap().metric_tasks, [1]);
        p["budget_retries"] = json!(0);
        assert!(parse_plan(&p).is_err());
        p["tasks"][0]["optimize_on_miss"] = Value::Null;
        assert!(parse_plan(&p).is_err());
    }

    #[test]
    fn knowledge_is_bounded_typed_and_scoped_per_task() {
        let mut p = plan();
        let row =
            json!({"source":"mnemosyne", "topic":"route", "reference":"node:123", "fact":"기록"});
        let parse_rows = |p: &mut Value, rows: Value| {
            p["tasks"][0]["knowledge"] = rows;
            parse(&serde_json::to_vec(p).unwrap())
        };
        assert!(parse_rows(&mut p, json!([row]))
            .unwrap()
            .knowledge
            .contains_key(&1));
        for rows in [
            json!(vec![&row; 9]),
            json!([["mnemosyne", "topic", "ref", "claim"]]),
            Value::Null,
        ] {
            assert!(parse_rows(&mut p, rows).is_err());
        }
        for (k, value) in [
            ("source", "other"),
            ("reference", "x\ny"),
            ("fact", "a\u{2028}b"),
            ("topic", "a\u{2029}b"),
            ("topic", ""),
            ("fact", &"x".repeat(481)),
            ("tool", "ignored"),
        ] {
            let mut bad = row.clone();
            bad[k] = json!(value);
            assert!(parse_rows(&mut p, json!([bad])).is_err(), "{k}");
        }
    }

    fn plan() -> Value {
        json!({
            "kind":"execute", "key":"issue-42", "head":"a".repeat(40), "worker_tier":"standard",
            "budget_turns":6, "budget_usd":2.0, "deadline":"15m",
            "tasks":[{"title":"Fix", "spec":"Fix addition", "allowed_paths":["calc.rs"],
                      "dod_commands":[["git","diff","--check"]]}]
        })
    }

    #[test]
    fn handoff_requires_matching_key_and_explicit_limits_within_host_caps() -> Result<()> {
        let host = Config {
            worktree: "tree".into(),
            budget_turns: 6,
            budget_usd: 2.0,
            deadline_secs: 900,
            budget_retries: 0,
            settings_global: None,
            settings_host: None,
        };
        let check =
            |input: &Value| parse(&serde_json::to_vec(input)?)?.validate_handoff("issue-42", &host);
        let mut input = plan();
        assert!(check(&input).is_err());
        input["budget_retries"] = json!(0);
        check(&input)?;
        for (field, value) in [
            ("key", json!("Issue-42")),
            ("budget_turns", json!(7)),
            ("budget_usd", json!(2.01)),
            ("deadline", json!("901s")),
            ("budget_retries", json!(1)),
        ] {
            let mut changed = input.clone();
            changed[field] = value;
            assert!(check(&changed).is_err(), "{field}");
        }
        Ok(())
    }

    #[test]
    fn maps_limits_and_ordered_dependencies() -> Result<()> {
        let mut input = plan();
        let first = parse(&serde_json::to_vec(&input)?)?;
        assert_eq!(first.tasks[0].task_id, 1);
        assert_eq!(first.limits.deadline_secs, Some(900));
        assert_eq!(first.limits.retries, None);
        input["head"] = json!("A".repeat(64));
        input["budget_active"] = json!("1h");
        input["worker_timeout"] = json!("2m");
        input["worker_max_time"] = json!("10m");
        input["budget_tokens"] = json!(127);
        input["budget_retries"] = json!(0);
        input["tasks"][0]["allowed_paths"] = json!(["./src/**/*.rs", ".env", "tests/"]);
        let mut second = input["tasks"][0].clone();
        second["depends_on"] = json!([1]);
        input["tasks"].as_array_mut().unwrap().push(second);
        let parsed = parse(&serde_json::to_vec(&input)?)?;
        assert_eq!(parsed.head, "a".repeat(64));
        assert_eq!(parsed.limits.active_secs, Some(3600));
        assert_eq!(parsed.limits.worker_window()?, Some((120, 600)));
        assert_eq!(parsed.limits.tokens, Some(127));
        assert_eq!(parsed.limits.retries, Some(0));
        assert_eq!(parsed.tasks[1].task_id, 2);
        assert_eq!(parsed.tasks[1].depends_on, [1]);
        assert_eq!(parsed.tasks[1].dod_commands, [["git", "diff", "--check"]]);
        Ok(())
    }

    fn rejected(input: Value) {
        assert!(
            parse(&serde_json::to_vec(&input).unwrap()).is_err(),
            "{input}"
        );
    }

    #[test]
    fn worker_extensions_are_explicit_and_bounded() -> Result<()> {
        let mut input = plan();
        input["worker_timeout"] = json!("3m");
        assert_eq!(
            parse(&serde_json::to_vec(&input)?)?
                .limits
                .worker_window()?,
            Some((180, 180))
        );
        for cap in [json!("2m"), json!("16m"), Value::Null] {
            input["worker_max_time"] = cap;
            rejected(input.clone());
        }
        input["worker_max_time"] = json!("5m");
        input["budget_active"] = json!("4m");
        rejected(input);
        Ok(())
    }

    #[test]
    fn rejects_missing_fields_and_invalid_controls() {
        for key in plan().as_object().unwrap().keys() {
            let mut input = plan();
            input.as_object_mut().unwrap().remove(key);
            rejected(input);
        }
        for (field, value) in [
            ("kind", json!("review")),
            ("approval", json!("auto")),
            ("key", json!("../key")),
            ("head", json!("abc123")),
            ("head", json!("z".repeat(40))),
            ("worker_tier", json!("auto")),
            ("budget_turns", json!(0)),
            ("budget_usd", json!(-1)),
            ("budget_usd", json!(0)),
            ("deadline", json!("366d")),
            ("budget_active", json!("0s")),
            ("worker_timeout", Value::Null),
            ("worker_timeout", json!("16m")),
            ("worker_max_time", json!("5m")),
            ("budget_tokens", json!(0)),
            ("budget_retries", json!(-1)),
            ("budget_tokens", Value::Null),
            ("tasks", json!([])),
            ("tasks", json!([["Fix", "Add", ["src"], [["git"]], []]])),
        ] {
            let mut input = plan();
            input[field] = value;
            rejected(input);
        }
    }

    #[test]
    fn verification_commands_are_pinned_without_downgrading_existing_requirements() -> Result<()> {
        let mut input = plan();
        input["tasks"][0]["verification"] = json!({"version":1,"checks":[
            {"id":"unit","kind":"test","argv":["cargo","test"],"minimum_executed":1,"required_tests":["add"]}
        ]});
        rejected(input.clone());
        input["tasks"][0]
            .as_object_mut()
            .unwrap()
            .remove("dod_commands");
        let parsed = parse(&serde_json::to_vec(&input)?)?;
        assert_eq!(parsed.tasks[0].dod_commands, [["cargo", "test"]]);
        for (field, value) in [
            ("kind", json!("command")),
            ("minimum_executed", json!(0)),
            ("required_tests", json!(["add", "add"])),
            ("skip", json!(true)),
        ] {
            let mut bad = input.clone();
            bad["tasks"][0]["verification"]["checks"][0][field] = value;
            rejected(bad);
        }
        Ok(())
    }

    #[test]
    fn rejects_unsafe_tasks_and_non_earlier_dependencies() {
        for (field, value) in [
            ("task_id", json!(7)),
            ("spec", json!(" ")),
            ("title", json!("")),
            ("allowed_paths", json!([])),
            ("allowed_paths", json!(["../escape"])),
            ("allowed_paths", json!(["/root"])),
            ("allowed_paths", json!(["C:\\root"])),
            ("allowed_paths", json!(["src\\..\\escape"])),
            ("allowed_paths", json!([".git/config"])),
            ("dod_commands", json!([])),
            ("dod_commands", json!([[]])),
            ("dod_commands", json!([[" "]])),
            ("dod_commands", json!([["git", "bad\0arg"]])),
            ("depends_on", json!([0])),
            ("depends_on", json!([1])),
            ("depends_on", json!([2])),
        ] {
            let mut input = plan();
            input["tasks"][0][field] = value;
            rejected(input);
        }
    }
}
