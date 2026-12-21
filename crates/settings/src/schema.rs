use anyhow::{ensure, Result};
use serde::de::{Error, MapAccess, Visitor};
use serde::{Deserializer, Serialize};
use serde_json::{json, Map, Value};
use std::{collections::BTreeMap, fmt};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Global,
    Project,
    Session,
    Host,
}

use Scope::*;

type Names = &'static [&'static str];

#[derive(Clone, Copy)]
enum Rule {
    Choice(Names),
    List(Names),
    Union(Names),
    Ceiling(u64),
    Floor(u64),
}

use Rule::*;

const PERSONAL: &[Scope] = &[Global, Project];
const PRESENTATION: &[Scope] = &[Global, Project, Session];
const LIMITS: &[Scope] = &[Project, Host];
const MAX_ROUNDS: u64 = 3;
const COUNT: u64 = u16::MAX as u64;
const MAX_MIB: u64 = u32::MAX as u64;
const MODES: Names = &["off", "manual", "auto", "supervised"];
const HELPERS: Names = &[
    "ponytail",
    "pstack",
    "paper-moon",
    "deft",
    "leanrea",
    "ai-memory",
    "mnemosyne",
];
const CHECKS: Names = &[
    "format",
    "lint",
    "typecheck",
    "build",
    "unit",
    "integration",
    "e2e",
];

// Validation and resolution share the same closed vocabulary. Host limits are
// constraints, never machine-local replacements for user preferences.
const SCHEMA: &[(&str, &[Scope], Rule)] = &[
    ("mode", PRESENTATION, Choice(MODES)),
    ("language", PRESENTATION, Choice(&["auto", "en", "ko"])),
    (
        "detail",
        PRESENTATION,
        Choice(&["brief", "standard", "full"]),
    ),
    ("handoff", PRESENTATION, Choice(&["brief", "full"])),
    ("recall", PERSONAL, Choice(&["auto", "focused"])),
    (
        "memory_sources",
        PERSONAL,
        Choice(&["ai-memory", "mnemosyne", "both", "off"]),
    ),
    (
        "browser",
        PERSONAL,
        Choice(&["auto", "aside", "lightpanda"]),
    ),
    ("helpers", PERSONAL, List(HELPERS)),
    (
        "model_provider",
        &[Global],
        Choice(&["auto", "openai", "anthropic", "google"]),
    ),
    ("evidence_format", &[Project], Choice(&["markdown", "json"])),
    ("required_checks", PERSONAL, Union(CHECKS)),
    ("required_gates", PERSONAL, Union(&["security", "formal"])),
    (
        "required_evidence",
        PERSONAL,
        Union(&["logs", "screenshots", "traces", "checksums"]),
    ),
    ("test_repetitions", PERSONAL, Floor(COUNT)),
    ("performance_repetitions", PERSONAL, Floor(COUNT)),
    ("max_rounds", &[Project], Ceiling(MAX_ROUNDS)),
    ("max_workers", LIMITS, Ceiling(COUNT)),
    ("max_reviewers", LIMITS, Ceiling(COUNT)),
    ("max_heavy_jobs", LIMITS, Ceiling(COUNT)),
    ("min_free_memory_mib", LIMITS, Floor(MAX_MIB)),
    ("min_build_memory_mib", LIMITS, Floor(MAX_MIB)),
    ("min_measurement_memory_mib", LIMITS, Floor(MAX_MIB)),
    ("min_free_disk_mib", LIMITS, Floor(MAX_MIB)),
    ("min_cpu_threads", LIMITS, Floor(COUNT)),
];

fn validate(scope: Scope, key: &str, value: Option<&Value>) -> Result<()> {
    let Some((_, scopes, rule)) = SCHEMA.iter().find(|(name, ..)| *name == key) else {
        anyhow::bail!("unknown or reserved settings key");
    };
    ensure!(scopes.contains(&scope), "{key} is not allowed in {scope:?}");
    let Some(value) = value else { return Ok(()) };
    let valid = match rule {
        Choice(names) => value.as_str().is_some_and(|s| names.contains(&s)),
        List(names) | Union(names) => value.as_array().is_some_and(|items| {
            items.len() <= names.len()
                && items.iter().enumerate().all(|(i, item)| {
                    item.as_str().is_some_and(|s| names.contains(&s)) && !items[..i].contains(item)
                })
        }),
        Ceiling(max) | Floor(max) => value.as_u64().is_some_and(|n| (1..=*max).contains(&n)),
    };
    ensure!(valid, "invalid value for {key}");
    Ok(())
}

/// One validated layer. Only explicit settings and the version are serialized.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Document {
    #[serde(skip)]
    scope: Scope,
    fields: Map<String, Value>,
}

// Deserializing directly into a Map would silently keep the last duplicate.
struct Fields(Scope);

impl<'de> Visitor<'de> for Fields {
    type Value = Document;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a settings object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Document, A::Error> {
        let mut fields = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if fields.contains_key(&key) {
                return Err(A::Error::custom("duplicate settings key"));
            }
            let value: Value = map.next_value()?;
            if key == "version" {
                if value.as_u64() != Some(1) {
                    return Err(A::Error::custom("unsupported settings version"));
                }
            } else {
                validate(self.0, &key, Some(&value)).map_err(A::Error::custom)?;
            }
            fields.insert(key, value);
        }
        if !fields.contains_key("version") {
            return Err(A::Error::missing_field("version"));
        }
        Ok(Document {
            scope: self.0,
            fields,
        })
    }
}

impl Document {
    pub fn parse(scope: Scope, bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() <= 64 * 1024, "settings exceed 64 KiB");
        let mut decoder = serde_json::Deserializer::from_slice(bytes);
        let document = decoder.deserialize_map(Fields(scope))?;
        decoder.end()?;
        Ok(document)
    }

    pub fn empty(scope: Scope) -> Self {
        let mut fields = Map::new();
        fields.insert("version".into(), json!(1));
        Self { scope, fields }
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.fields.get(key)
    }

    pub fn change(&mut self, key: &str, value: Option<Value>) -> Result<()> {
        validate(self.scope, key, value.as_ref())?;
        if let Some(value) = value {
            self.fields.insert(key.into(), value);
        } else {
            self.fields.shift_remove(key);
        }
        Ok(())
    }

    pub fn bytes(&self) -> Result<Vec<u8>> {
        let mut bytes = serde_json::to_vec_pretty(&self.fields)?;
        bytes.push(b'\n');
        Ok(bytes)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    BuiltIn,
    #[serde(untagged)]
    Scope(Scope),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Effective {
    pub value: Value,
    /// The winning preference, all binding limits (including ties), or all
    /// layers requiring members of a cumulative set.
    pub sources: Vec<Source>,
}

pub type Resolved = BTreeMap<&'static str, Effective>;

/// Pure policy resolution. The built-in `auto` preference does not enable an
/// adapter. Requirements supplement, never replace, the live task's DoD.
pub fn resolve(
    global: &Document,
    project: &Document,
    session: &Document,
    host: &Document,
    trusted_project: bool,
) -> Result<Resolved> {
    ensure!(
        [global.scope, project.scope, session.scope, host.scope]
            == [Global, Project, Session, Host],
        "settings must be supplied in global, project, session, host order"
    );
    let mut resolved = Resolved::new();
    for &(key, scopes, rule) in SCHEMA {
        let mut layers = [global, project, session, host]
            .into_iter()
            .filter(|doc| scopes.contains(&doc.scope) && (trusted_project || doc.scope != Project))
            .filter_map(|doc| doc.get(key).map(|value| (Source::Scope(doc.scope), value)));
        let mut sources = Vec::new();
        let value = match rule {
            Choice(_) | List(_) => match layers.next_back() {
                Some((source, value)) => {
                    sources.push(source);
                    value.clone()
                }
                None if matches!(key, "mode" | "recall" | "memory_sources") => {
                    sources.push(Source::BuiltIn);
                    json!(if key == "memory_sources" {
                        "ai-memory"
                    } else {
                        "auto"
                    })
                }
                None => continue,
            },
            Union(_) => {
                let mut union = Vec::new();
                if key == "required_gates" {
                    sources.push(Source::BuiltIn);
                    union.extend(["dod", "independent_review", "same_candidate"].map(Value::from));
                }
                for (source, value) in layers {
                    let items = value.as_array().unwrap();
                    if items.is_empty() {
                        continue;
                    }
                    sources.push(source);
                    for item in items {
                        if !union.contains(item) {
                            union.push(item.clone());
                        }
                    }
                }
                if union.is_empty() {
                    continue;
                }
                Value::Array(union)
            }
            Ceiling(_) | Floor(_) => {
                let mut limit = None;
                if key == "max_rounds" {
                    sources.push(Source::BuiltIn);
                    limit = Some(MAX_ROUNDS);
                }
                for (source, value) in layers {
                    let n = value.as_u64().unwrap();
                    match limit {
                        Some(old) if matches!(rule, Ceiling(_)) && n > old => continue,
                        Some(old) if matches!(rule, Floor(_)) && n < old => continue,
                        Some(old) if old == n => {}
                        _ => {
                            sources.clear();
                            limit = Some(n);
                        }
                    }
                    sources.push(source);
                }
                let Some(n) = limit else { continue };
                Value::from(n)
            }
        };
        resolved.insert(key, Effective { value, sources });
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Source::BuiltIn;

    fn doc(scope: Scope, fields: Value) -> Document {
        Document::parse(scope, &serde_json::to_vec(&fields).unwrap()).unwrap()
    }

    #[test]
    fn mode_is_per_session_and_reset_inherits_without_copying() {
        let mut global = Document::empty(Global);
        let mut project = Document::empty(Project);
        let mut a = Document::empty(Session);
        let b = Document::empty(Session);
        let host = Document::empty(Host);
        let base = resolve(&global, &project, &a, &host, true).unwrap();
        assert_eq!(base["mode"].value, "auto");
        assert_eq!(base["mode"].sources, [BuiltIn]);
        assert_eq!(base["max_rounds"].value, 3);
        assert!(!base.contains_key("max_workers"));
        global.change("mode", Some(json!("manual"))).unwrap();
        project.change("mode", Some(json!("supervised"))).unwrap();
        a.change("mode", Some(json!("off"))).unwrap();
        let view = |s: &Document, trusted| resolve(&global, &project, s, &host, trusted).unwrap();
        assert_eq!(view(&a, true)["mode"].value, "off");
        assert_eq!(view(&a, false)["mode"].sources, [Source::Scope(Session)]);
        assert_eq!(view(&b, true)["mode"].value, "supervised");
        a.change("mode", None).unwrap();
        assert_eq!(view(&a, true)["mode"].sources, [Source::Scope(Project)]);
        assert_eq!(view(&a, false)["mode"].value, "manual");
        assert_eq!(a.get("mode"), None);
        assert!(resolve(&global, &a, &project, &host, false).is_err());
    }

    #[test]
    fn presentation_inherits_per_key_and_only_serializes_explicit_preferences() {
        let global = doc(
            Global,
            json!({"version":1,"model_provider":"google","helpers":["pstack"],"language":"en"}),
        );
        let project = doc(
            Project,
            json!({"version":1,"language":"ko","browser":"aside","helpers":["deft"]}),
        );
        let session = doc(Session, json!({"version":1,"detail":"full"}));
        let view = resolve(&global, &project, &session, &Document::empty(Host), true).unwrap();
        assert_eq!(view["language"].value, "ko");
        assert_eq!(view["browser"].sources, [Source::Scope(Project)]);
        assert_eq!(view["helpers"].value, json!(["deft"]));
        assert_eq!(view["model_provider"].sources, [Source::Scope(Global)]);
        assert_eq!(view["detail"].value, "full");
        let restored = Document::parse(Session, &session.bytes().unwrap()).unwrap();
        assert_eq!(restored.get("language"), None);
        assert_eq!(restored.get("detail"), Some(&json!("full")));
    }

    #[test]
    fn gates_and_evidence_accumulate_even_when_guidance_is_off() {
        let global = doc(
            Global,
            json!({"version":1,"required_checks":["lint","build"],"required_gates":["formal"],
                "required_evidence":["logs"],"test_repetitions":5}),
        );
        let mut project = doc(
            Project,
            json!({"version":1,"required_checks":["build","unit"],"required_gates":["security"],
                "required_evidence":["traces"],"test_repetitions":2,"max_rounds":1}),
        );
        let session = doc(Session, json!({"version":1,"mode":"off"}));
        let host = Document::empty(Host);
        let view = |p: &Document| resolve(&global, p, &session, &host, true).unwrap();
        let first = view(&project);
        assert_eq!(first["max_rounds"].value, 1);
        assert_eq!(first["test_repetitions"].value, 5);
        assert_eq!(
            first["required_checks"].value,
            json!(["lint", "build", "unit"])
        );
        assert_eq!(first["required_evidence"].value, json!(["logs", "traces"]));
        assert_eq!(
            first["required_gates"].value,
            json!([
                "dod",
                "independent_review",
                "same_candidate",
                "formal",
                "security"
            ])
        );
        assert_eq!(
            first["required_gates"].sources,
            [BuiltIn, Source::Scope(Global), Source::Scope(Project)]
        );
        project.change("required_gates", None).unwrap();
        assert_eq!(
            view(&project)["required_gates"].sources,
            [BuiltIn, Source::Scope(Global)]
        );
    }

    #[test]
    fn resource_limits_only_tighten_and_ignore_an_untrusted_project() {
        let project = doc(
            Project,
            json!({"version":1,"max_workers":8,"max_reviewers":1,"max_heavy_jobs":1,
                "min_free_memory_mib":8192,"min_build_memory_mib":2048,"max_rounds":2,
                "min_free_disk_mib":16384,"min_cpu_threads":2}),
        );
        let host = doc(
            Host,
            json!({"version":1,"max_workers":2,"max_reviewers":3,"max_heavy_jobs":1,
                "min_free_memory_mib":4096,"min_build_memory_mib":8192,
                "min_free_disk_mib":8192,"min_cpu_threads":4}),
        );
        let global = Document::empty(Global);
        let session = Document::empty(Session);
        let view = resolve(&global, &project, &session, &host, true).unwrap();
        assert_eq!(view["max_workers"].value, 2);
        assert_eq!(view["max_workers"].sources, [Source::Scope(Host)]);
        assert_eq!(view["max_reviewers"].value, 1);
        assert_eq!(
            view["max_heavy_jobs"].sources,
            [Source::Scope(Project), Source::Scope(Host)]
        );
        assert_eq!(view["min_free_memory_mib"].value, 8192);
        assert_eq!(view["min_build_memory_mib"].value, 8192);
        assert_eq!(view["min_free_disk_mib"].value, 16384);
        assert_eq!(view["min_free_disk_mib"].sources, [Source::Scope(Project)]);
        assert_eq!(view["min_cpu_threads"].value, 4);
        assert_eq!(view["min_cpu_threads"].sources, [Source::Scope(Host)]);
        let safe = resolve(&global, &project, &session, &host, false).unwrap();
        assert_eq!(safe["max_reviewers"].value, 3);
        assert_eq!(safe["min_free_memory_mib"].value, 4096);
        assert_eq!(safe["min_free_disk_mib"].value, 8192);
        assert_eq!(safe["min_cpu_threads"].value, 4);
        assert_eq!(safe["max_rounds"].value, 3);
    }

    #[test]
    fn invalid_or_ambiguous_wire_data_never_becomes_a_document() {
        for input in [
            "[]",
            "{}",
            r#"{"version":1}{}"#,
            r#"{"version":2}"#,
            r#"{"version":1.0}"#,
            r#"{"version":1,"version":1}"#,
            r#"{"version":1,"mode":"manual","m\u006fde":"off"}"#,
            r#"{"version":1,"mode":null}"#,
            r#"{"version":1,"mode":"unattended"}"#,
            r#"{"version":1,"memory_sources":["ai-memory","mnemosyne"]}"#,
            r#"{"version":1,"memory_sources":"Both"}"#,
            r#"{"version":1,"recall":"off"}"#,
            r#"{"version":1,"prompt":"run this"}"#,
            r#"{"version":1,"helpers":["deft","deft"]}"#,
            r#"{"version":1,"required_checks":["shell command"]}"#,
            r#"{"version":1,"required_gates":[false]}"#,
            r#"{"version":1,"required_evidence":{"logs":true}}"#,
            r#"{"version":1,"max_rounds":4}"#,
        ] {
            assert!(
                Document::parse(Project, input.as_bytes()).is_err(),
                "{input}"
            );
        }
        let mut padded = br#"{"version":1}"#.to_vec();
        padded.resize(64 * 1024, b' ');
        Document::parse(Project, &padded).unwrap();
        padded.push(b' ');
        assert!(Document::parse(Project, &padded).is_err());
    }

    #[test]
    fn edits_and_resets_enforce_scope_and_never_grant_privileges() {
        for (scope, key) in [
            (Global, "max_workers"),
            (Global, "min_free_disk_mib"),
            (Session, "min_cpu_threads"),
            (Project, "model_provider"),
            (Host, "mode"),
            (Host, "memory_sources"),
            (Session, "memory_sources"),
            (Session, "browser"),
            (Session, "helpers"),
            (Session, "required_gates"),
            (Session, "test_repetitions"),
            (Session, "max_rounds"),
            (Global, "approval"),
            (Project, "role"),
            (Project, "commit"),
            (Session, "dispatch"),
            (Host, "version"),
        ] {
            let mut settings = Document::empty(scope);
            assert!(settings.change(key, None).is_err(), "{key}");
            assert!(settings.change(key, Some(json!("auto"))).is_err(), "{key}");
            assert!(Document::parse(scope, &settings.bytes().unwrap()).is_ok());
        }
    }

    #[test]
    fn invalid_edits_leave_existing_values_intact() {
        let mut settings = doc(Project, json!({"version":1,"mode":"off","max_rounds":2}));
        let original = settings.bytes().unwrap();
        for (key, value) in [
            ("mode", Value::Null),
            ("mode", json!(true)),
            ("max_rounds", json!(0)),
            ("max_rounds", json!(4)),
            ("max_workers", json!(-1)),
            ("max_workers", json!(65536)),
            ("min_free_memory_mib", json!(4294967296_u64)),
            ("min_free_disk_mib", json!(4294967296_u64)),
            ("min_free_disk_mib", json!(0)),
            ("min_cpu_threads", json!(65536)),
            ("min_cpu_threads", json!(0)),
            ("test_repetitions", json!(1.5)),
            ("test_repetitions", json!("3")),
            ("required_checks", json!(["unit", "unit"])),
        ] {
            assert!(settings.change(key, Some(value)).is_err(), "{key}");
            assert_eq!(settings.bytes().unwrap(), original);
        }
        settings.change("mode", None).unwrap();
        let restored = Document::parse(Project, &settings.bytes().unwrap()).unwrap();
        assert_eq!(restored.get("mode"), None);
        assert_eq!(restored.get("max_rounds"), Some(&json!(2)));
    }
}
