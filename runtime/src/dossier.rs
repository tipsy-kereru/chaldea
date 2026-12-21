//! Review Dossier builder for Verification-First review automation (D042).
//!
//! Assembles mechanical verification receipts, Feature Map coverage, protected
//! criteria checks, local UI/VLM assessments, and session hygiene into one
//! deterministic pre-review JSON gate.

use crate::{profile::EvidenceOutcome, session_ledger::SessionCheckReport};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use EvidenceOutcome::{Blocked, Fail, Pass};

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CriteriaGuard {
    Na,
    Clean,
    Unobserved,
    Missing,
    Suppression,
    Dependency,
    Weakened,
}

impl CriteriaGuard {
    pub(crate) fn outcome(self) -> EvidenceOutcome {
        match self {
            Self::Na | Self::Clean => Pass,
            Self::Unobserved => Blocked("missing-criteria-baseline"),
            Self::Missing => Blocked("missing-protected-path"),
            Self::Suppression => Blocked("unapproved-suppression"),
            Self::Dependency => Fail("forbidden-import"),
            Self::Weakened => Fail("weakened-criteria"),
        }
    }
}

pub struct DossierInput<'a> {
    pub revision: &'a str,
    pub mechanical: EvidenceOutcome,
    pub visual: EvidenceOutcome,
    pub focus: EvidenceOutcome,
    pub changed_paths: &'a BTreeSet<String>,
    pub feature_sources: &'a [(&'a str, &'a [String])],
    pub criteria: CriteriaGuard,
    pub checks: &'a [Value],
    pub session_check: Option<anyhow::Result<SessionCheckReport>>,
    pub has_ui_features: bool,
}

fn answer(outcome: EvidenceOutcome) -> &'static str {
    match outcome {
        Pass => "pass",
        Fail(_) => "fail",
        Blocked(_) => "blocked",
    }
}

pub fn build_dossier(input: &DossierInput<'_>) -> Value {
    let mut mapped_features = BTreeSet::new();
    let mut all_mapped_files = BTreeSet::new();
    for &(feature_id, sources) in input.feature_sources {
        for src in sources {
            all_mapped_files.insert(src.as_str());
            if input.changed_paths.contains(src) {
                mapped_features.insert(feature_id);
            }
        }
    }
    let unmapped_changed_files: Vec<&String> = input
        .changed_paths
        .iter()
        .filter(|p| !all_mapped_files.contains(p.as_str()))
        .collect();

    let mechanical = input.mechanical.merge(input.criteria.outcome());
    let (visual, focus) = if input.has_ui_features {
        (input.visual, input.focus)
    } else {
        (Pass, Pass)
    };
    let mut bounce_reasons = Vec::new();
    for observed in [input.mechanical, visual, focus] {
        if let Fail(reason) = observed {
            bounce_reasons.push(format!("verification_failed:{reason}"));
        }
    }
    match input.criteria {
        CriteriaGuard::Dependency => bounce_reasons.push("criteria_guard:dependency".into()),
        CriteriaGuard::Weakened => bounce_reasons.push("criteria_guard:weakened".into()),
        _ => {}
    }
    let sessions = match &input.session_check {
        Some(Ok(sc)) if !sc.passed => {
            bounce_reasons.push(format!(
                "open_or_unconfirmed_sessions:completed={},unconfirmed={}",
                sc.open_completed_sessions, sc.unconfirmed_exits
            ));
            Fail("dossier-bounced")
        }
        Some(Err(_)) => Blocked("session-check-unavailable"),
        _ => Pass,
    };
    let undisturbed = focus.merge(sessions);
    let aggregate = mechanical.merge(visual).merge(undisturbed);
    let (verdict, reason) = aggregate.verdict();
    let gate_verdict = match aggregate {
        Fail(_) => "BOUNCE_TO_WORKER",
        Blocked(_) => "BLOCKED",
        Pass => "READY_FOR_REVIEW",
    };

    let mut review_focus_items: Vec<String> = Vec::new();
    if !unmapped_changed_files.is_empty() {
        review_focus_items.push(format!(
            "Check whether {} changed file(s) outside Feature Map require new scenario coverage.",
            unmapped_changed_files.len()
        ));
    }
    if gate_verdict == "BLOCKED" {
        review_focus_items.push(format!(
            "Resolve blocked verification/assessment condition before PASS: {reason}"
        ));
    }
    if gate_verdict == "READY_FOR_REVIEW" {
        review_focus_items.push(
            "Tier 0/1 mechanical gates passed; focus independent review on semantics, edge cases, and trust boundaries."
                .to_owned(),
        );
    }

    let session_hygiene = match &input.session_check {
        Some(Err(_)) => json!({"status": "blocked"}),
        Some(Ok(sc)) => json!({
            "run_id": sc.run_id,
            "open_completed_sessions": sc.open_completed_sessions,
            "open_active_sessions": sc.open_active_sessions,
            "unconfirmed_exits": sc.unconfirmed_exits,
            "closed_sessions": sc.closed_sessions,
            "status": if sc.passed { "pass" } else { "fail" },
        }),
        None => json!({
            "status": "unobserved",
        }),
    };

    json!({
        "schema_version": 1,
        "identity": {
            "revision": input.revision,
            "generated_at": crate::store::utc_now(),
        },
        "three_questions": {
            "state_changed_as_intended": answer(mechanical),
            "user_saw_right_result": if input.has_ui_features { answer(visual) } else { "na" },
            "user_and_invariants_undisturbed": answer(undisturbed),
        },
        "feature_map_coverage": {
            "changed_files": input.changed_paths,
            "mapped_features": mapped_features,
            "unmapped_changed_files": unmapped_changed_files,
        },
        "criteria_guard": {
            "status": input.criteria,
        },
        "verification": {
            "verdict": verdict,
            "reason": reason,
            "checks": input.checks,
        },
        "session_hygiene": session_hygiene,
        "review_focus_items": review_focus_items,
        "gate_verdict": gate_verdict,
        "bounce_reasons": bounce_reasons,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ui_checks() -> Vec<Value> {
        vec![json!({
            "id": "ui-save",
            "artifacts": [
                {"kind": "frames"},
                {"kind": "focus"},
                {"kind": "visual"}
            ]
        })]
    }

    #[test]
    fn dossier_passes_when_all_three_questions_and_sessions_pass() {
        let session = SessionCheckReport {
            run_id: "r1".into(),
            final_gate: false,
            passed: true,
            open_completed_sessions: 0,
            open_active_sessions: 0,
            unconfirmed_exits: 0,
            closed_sessions: 1,
            blocking: vec![],
        };
        let dossier = build_dossier(&DossierInput {
            revision: "abc:0000",
            mechanical: Pass,
            visual: Pass,
            focus: Pass,
            changed_paths: &BTreeSet::from(["src/save.tsx".into()]),
            feature_sources: &[("F-save", &["src/save.tsx".into()])],
            criteria: CriteriaGuard::Clean,
            checks: &ui_checks(),
            session_check: Some(Ok(session)),
            has_ui_features: true,
        });
        assert_eq!(dossier["gate_verdict"], "READY_FOR_REVIEW");
        assert_eq!(
            dossier["three_questions"]["state_changed_as_intended"],
            "pass"
        );
        assert_eq!(dossier["three_questions"]["user_saw_right_result"], "pass");
        assert_eq!(
            dossier["three_questions"]["user_and_invariants_undisturbed"],
            "pass"
        );
        assert_eq!(
            dossier["feature_map_coverage"]["unmapped_changed_files"],
            json!([])
        );
    }

    #[test]
    fn dossier_bounces_worker_on_open_completed_session_or_focus_steal() {
        let leaked = SessionCheckReport {
            run_id: "r1".into(),
            final_gate: false,
            passed: false,
            open_completed_sessions: 1,
            open_active_sessions: 0,
            unconfirmed_exits: 0,
            closed_sessions: 0,
            blocking: vec![],
        };
        let dossier = build_dossier(&DossierInput {
            revision: "abc:0000",
            mechanical: Pass,
            visual: Pass,
            focus: Pass,
            changed_paths: &BTreeSet::from(["src/save.tsx".into()]),
            feature_sources: &[("F-save", &["src/save.tsx".into()])],
            criteria: CriteriaGuard::Clean,
            checks: &ui_checks(),
            session_check: Some(Ok(leaked)),
            has_ui_features: true,
        });
        assert_eq!(dossier["gate_verdict"], "BOUNCE_TO_WORKER");
        assert_eq!(
            dossier["three_questions"]["user_and_invariants_undisturbed"],
            "fail"
        );

        let stolen = build_dossier(&DossierInput {
            revision: "abc:0000",
            mechanical: Pass,
            visual: Pass,
            focus: Fail("focus-stolen-or-wrong-window"),
            changed_paths: &BTreeSet::from(["src/save.tsx".into()]),
            feature_sources: &[("F-save", &["src/save.tsx".into()])],
            criteria: CriteriaGuard::Clean,
            checks: &ui_checks(),
            session_check: None,
            has_ui_features: true,
        });
        assert_eq!(stolen["gate_verdict"], "BOUNCE_TO_WORKER");
        assert_eq!(
            stolen["three_questions"]["state_changed_as_intended"],
            "pass"
        );
        assert_eq!(stolen["three_questions"]["user_saw_right_result"], "pass");
        assert_eq!(
            stolen["three_questions"]["user_and_invariants_undisturbed"],
            "fail"
        );
    }

    #[test]
    fn dossier_blocks_on_inconclusive_visual_and_flags_unmapped_files() {
        let dossier = build_dossier(&DossierInput {
            revision: "abc:0000",
            mechanical: Pass,
            visual: Blocked("visual-inconclusive"),
            focus: Pass,
            changed_paths: &BTreeSet::from(["src/unmapped.tsx".into()]),
            feature_sources: &[("F-save", &["src/save.tsx".into()])],
            criteria: CriteriaGuard::Clean,
            checks: &ui_checks(),
            session_check: None,
            has_ui_features: true,
        });
        assert_eq!(dossier["gate_verdict"], "BLOCKED");
        assert_eq!(
            dossier["three_questions"]["user_saw_right_result"],
            "blocked"
        );
        assert_eq!(
            dossier["feature_map_coverage"]["unmapped_changed_files"],
            json!(["src/unmapped.tsx"])
        );
    }
}
