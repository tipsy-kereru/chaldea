use super::super::{agy::parse_agy_stream_json, Event, Harness, Tool, WritePolicy};
use crate::disk_gate::{matches_allowed, valid_allowed_path};
use std::fmt::Write;

// Exhaust small alphabets by length, so the first failing word is a shortest witness.
fn words(radix: usize, bounds: std::ops::RangeInclusive<u32>, mut check: impl FnMut(&[usize])) {
    for len in bounds {
        let mut word = vec![0; len as usize];
        for mut code in 0..radix.pow(len) {
            for digit in &mut word {
                *digit = code % radix;
                code /= radix;
            }
            check(&word);
        }
    }
}

#[test]
fn scope_uses_whole_components_and_never_allows_traversal() {
    let atoms = ["src", "src2", "x.rs", ".."];
    words(atoms.len(), 1..=4, |word| {
        let parts: Vec<_> = word.iter().map(|&i| atoms[i]).collect();
        let path = parts.join("/");
        let safe = !word.contains(&3);
        let rooted = safe && word[0] == 0;
        let rust_file = rooted && word.last() == Some(&2);
        for separator in ["/", "\\"] {
            let scope = parts.join(separator);
            assert_eq!(valid_allowed_path(&scope), safe, "scope={scope:?}");
            for bad in ["/", "\\\\host\\", "C:", ".git/", "./.GiT\\", "../", "..\\"] {
                assert!(
                    !valid_allowed_path(&format!("{bad}{scope}")),
                    "{bad:?} + {scope:?}"
                );
            }
        }
        for (pattern, expected) in [
            ("src", rooted),
            ("src/", rooted && word.len() > 1),
            ("src/*.rs", rust_file && word.len() == 2),
            ("./src\\**\\*.rs", rust_file),
            ("**/*", safe),
        ] {
            assert_eq!(
                matches_allowed(&path, pattern),
                expected,
                "{pattern:?} vs {path:?}"
            );
        }
    });
}

#[test]
fn reviewer_authority_is_independent_of_worker_scope_and_approval() -> anyhow::Result<()> {
    use WritePolicy::{PathRules, PostAudit, ReadOnly};
    let dir = tempfile::tempdir()?;
    for harness in [Harness::Claude, Harness::Codex, Harness::Agy, Harness::Omp] {
        for approval in ["ask", "auto"] {
            for scope in [
                vec![],
                vec!["x.rs".into()],
                vec!["src/**/*.rs".into(), "tests/".into()],
            ] {
                let worker = match harness {
                    _ if scope.is_empty() => ReadOnly,
                    Harness::Codex => PostAudit,
                    _ if approval == "ask" => ReadOnly,
                    Harness::Claude => PathRules,
                    _ => PostAudit,
                };
                for (role, expected) in [("reviewer", ReadOnly), ("worker", worker)] {
                    let case = (harness.name(), role, approval, &scope);
                    assert_eq!(
                        harness.write_policy(role, approval, dir.path(), &scope)?,
                        expected,
                        "{case:?}"
                    );
                    // OMP also selects the process tool list from this predicate directly.
                    assert_eq!(
                        harness.writable(role, approval, &scope),
                        expected != ReadOnly,
                        "{case:?}"
                    );
                }
            }
            for escape in ["src/../file", "src\\..\\file", "src/.git/config"] {
                let paths = ["src".into(), escape.into()];
                assert!(
                    harness
                        .write_policy("worker", approval, dir.path(), &paths)
                        .is_err(),
                    "{} {approval} {escape}",
                    harness.name()
                );
            }
        }
    }
    Ok(())
}

const STEPS: [&str; 4] = [
    r#"{"event":"step_update","step_update":{"step_index":0,"step_type":"tool","tool_name":"write_file","state":"RUNNING"}}"#,
    r#"{"event":"step_update","step_update":{"step_index":0,"step_type":"tool","tool_name":"write_file","state":"DONE"}}"#,
    r#"{"event":"step_update","step_update":{"step_index":1,"step_type":"tool","tool_name":"write_file","state":"DONE"}}"#,
    r#"{"event":"step_update","step_update":{"step_index":0,"step_type":"tool","tool_name":"write_file","state":"ERROR","tool_info":{"error":"permission check failed"}}}"#,
];
const RESULT: &str = r#"{"event":"result","result":{"status":"SUCCESS","response":"VERDICT: PASS","usage":{"input_tokens":7}}}"#;

fn check_stream(
    mut input: String,
    mut expected: Vec<Event>,
    denied: bool,
    witness: impl std::fmt::Debug,
) {
    // A duplicate terminal snapshot is neither another charge nor another verdict.
    writeln!(input, "{RESULT}\n{RESULT}").unwrap();
    if denied {
        expected.extend([Event::ToolDenied(Tool::Write), Event::TurnFailed]);
    } else {
        expected.push(Event::TurnCompleted);
    }
    let turn = parse_agy_stream_json(&input, "", 0);
    let retained = expected.len().min(128);
    assert_eq!(turn.log.events, expected[..retained], "{witness:?}");
    assert_eq!(
        turn.log.dropped,
        (expected.len() - retained) as u64,
        "{witness:?}"
    );
    assert_eq!(
        turn.permission_denials.len(),
        usize::from(denied),
        "{witness:?}"
    );
    assert_eq!(
        turn.verdict.as_deref(),
        (!denied).then_some("pass"),
        "{witness:?}"
    );
    assert_eq!(turn.input_tokens, Some(7), "{witness:?}");
}

#[test]
fn shuffled_duplicate_snapshots_keep_distinct_steps_and_late_denials() {
    words(STEPS.len(), 0..=4, |word| {
        let mut input = String::new();
        let mut expected = Vec::new();
        for (i, &step) in word.iter().enumerate() {
            writeln!(input, "{}", STEPS[step]).unwrap();
            if !word[..i].contains(&step) {
                match step {
                    0 => expected.push(Event::ToolRequested(Tool::Write)),
                    1 | 2 => expected.push(Event::ToolCompleted(Tool::Write)),
                    _ => (), // Policy denials are reported at turn end.
                }
            }
        }
        check_stream(input, expected, word.contains(&3), word);
    });
}

#[test]
fn overflow_preserves_the_first_128_events_without_hiding_denials() {
    for count in 125..=130 {
        for stride in [1, 131] {
            // Coprime to each count: a permutation, not a sample.
            let mut input = String::new();
            let mut expected = Vec::new();
            for i in 0..count {
                let index = 1 + i * stride % count;
                let (name, tool) = if index % 2 == 0 {
                    ("read_file", Tool::Read)
                } else {
                    ("command", Tool::Shell)
                };
                let step = format!(
                    r#"{{"event":"step_update","step_update":{{"step_type":"tool","step_index":{index},"state":"DONE","tool_name":"{name}"}}}}"#
                );
                writeln!(input, "{step}\n{step}").unwrap();
                expected.push(Event::ToolCompleted(tool));
            }
            // Replay an early retained snapshot after the log fills.
            let first = input.lines().next().unwrap().len() + 1;
            input.extend_from_within(..first);
            check_stream(
                input.clone(),
                expected.clone(),
                false,
                (count, stride, false),
            );
            writeln!(input, "{0}\n{0}", STEPS[3]).unwrap();
            check_stream(input, expected, true, (count, stride, true));
        }
    }
}
