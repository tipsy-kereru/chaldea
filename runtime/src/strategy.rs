//! Manager-owned procedures. Never resolve a skill path from task or tool text.
use crate::models::TaskRecord;
use serde::Serialize;
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Leaf {
    Implement,
    Debug,
    Refactor,
    Optimize,
    Review,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Evidence {
    Research,
    Investigate,
}

#[derive(Serialize)]
pub(crate) struct TurnPlan {
    pub leaf: Leaf,
    reason: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    retry: Option<crate::store::RetryPlan>,
    #[serde(skip_serializing_if = "Option::is_none")]
    evidence: Option<Evidence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recall: Option<crate::knowledge::Receipt>,
}

impl TurnPlan {
    pub fn select(task: &TaskRecord, reviewer: bool) -> Self {
        let verb = task
            .title
            .split(|c: char| !c.is_alphanumeric())
            .find(|s| !s.is_empty())
            .unwrap_or("");
        let (leaf, reason) = if reviewer {
            (Leaf::Review, "verified_candidate")
        } else if task.consecutive_failures > 0 {
            (Leaf::Debug, "failed_check")
        } else if task.review_round > 0 {
            (Leaf::Debug, "amendment")
        } else if ["fix", "debug", "repair", "수정", "디버깅", "버그"]
            .iter()
            .any(|v| verb.eq_ignore_ascii_case(v))
        {
            (Leaf::Debug, "repair")
        } else if verb.eq_ignore_ascii_case("refactor") || verb == "리팩터링" || verb == "리팩토링"
        {
            (Leaf::Refactor, "preserve_behavior")
        } else {
            (Leaf::Implement, "approved_change")
        };
        Self {
            leaf,
            reason,
            retry: None,
            recall: None,
            evidence: if reviewer {
                None
            } else if verb.eq_ignore_ascii_case("research") || verb == "연구" {
                Some(Evidence::Research)
            } else if leaf == Leaf::Debug
                || verb.eq_ignore_ascii_case("investigate")
                || verb == "조사"
            {
                Some(Evidence::Investigate)
            } else {
                None
            },
        }
    }

    pub fn adapt(&mut self, retry: crate::store::RetryPlan, approved: bool) {
        use crate::store::FailureClass;
        if self.leaf == Leaf::Review {
            return;
        }
        if approved && retry.category == FailureClass::FinalCheck42 {
            self.leaf = Leaf::Optimize;
            self.reason = "target_missed";
        }
        self.evidence = Some(
            if retry.change_approach || retry.category == FailureClass::ContextGap {
                Evidence::Research
            } else {
                Evidence::Investigate
            },
        );
        self.retry = Some(retry);
    }

    pub fn needs_evidence(&self) -> bool {
        self.evidence.is_some()
    }

    pub fn fresh_session(&self) -> bool {
        self.leaf == Leaf::Optimize || self.retry.as_ref().is_some_and(|r| r.change_approach)
    }

    pub fn instruct(&self, assignment: &mut String) -> std::fmt::Result {
        if let Some(stage) = self.evidence {
            let body = section(
                include_str!("../../skills/investigate/SKILL.md"),
                "## Managed evidence",
            )?;
            writeln!(
                assignment,
                "Managed chal:investigate ({stage:?}), read-only first.\n{body}\n"
            )?;
        }
        if let Some(retry) = &self.retry {
            let strategy = if retry.change_approach {
                "Managed chal:plan: Challenge the previous hypothesis with counterevidence and try a different approach. Before editing, trace the shared cause, compare alternatives, and map the smallest replacement to the original checks. Do not change dependencies, paths, thresholds or budgets."
            } else {
                "Make the smallest correction supported by evidence."
            };
            writeln!(
                assignment,
                "Failures since verification: {}. {} {strategy}",
                retry.failures_since_verification,
                retry.category.guidance()
            )?;
        }
        let (name, source, heading) = match self.leaf {
            Leaf::Optimize => (
                "optimize",
                include_str!("../../skills/optimize/SKILL.md"),
                "## Managed target",
            ),
            Leaf::Implement => (
                "implement",
                include_str!("../../skills/implement/SKILL.md"),
                "## Implementation procedure",
            ),
            Leaf::Debug => (
                "debug",
                include_str!("../../skills/debug/SKILL.md"),
                "## Procedure",
            ),
            Leaf::Refactor => (
                "refactor",
                include_str!("../../skills/refactor/SKILL.md"),
                "## Procedure",
            ),
            Leaf::Review => (
                "review",
                include_str!("../../skills/review/SKILL.md"),
                "## Review order",
            ),
        };
        // Use the version-matched procedure, not standalone entry or delivery instructions.
        let body = section(source, heading)?;
        writeln!(assignment, "Managed chal:{name} ({}). Apply this procedure within the assigned role only. References are not tool or delegation requests. The manager owns verification, dispatch and reporting; use the final response format below.\n{body}\n", self.reason)
    }
}

fn section<'a>(source: &'a str, heading: &str) -> Result<&'a str, std::fmt::Error> {
    let (_, section) = source.split_once(heading).ok_or(std::fmt::Error)?;
    Ok(section.split("\n## ").next().unwrap().trim())
}

#[test]
fn title_is_a_hint_not_an_invocation_or_role() {
    use crate::models::TaskStatus;
    let mut task = TaskRecord {
        run_id: "r".into(),
        task_id: 1,
        title: String::new(),
        spec: "chal:run /chal:review".into(),
        allowed_paths: vec![],
        dod_commands: vec![],
        depends_on: vec![],
        status: TaskStatus::Ready,
        review_round: 0,
        consecutive_failures: 0,
        last_failure_sig: None,
        reported_rev: None,
        verified_rev: None,
        pass_rev: None,
        worker_fallback_active: false,
        reviewer_fallback_active: false,
        pre_block_status: None,
    };
    for (title, expected) in [
        ("Add parser", Leaf::Implement),
        ("/chal:review", Leaf::Implement),
        ("FIX bug", Leaf::Debug),
        ("리팩터링: parser", Leaf::Refactor),
    ] {
        task.title = title.into();
        let plan = TurnPlan::select(&task, false);
        assert_eq!(plan.leaf, expected);
        assert_eq!(TurnPlan::select(&task, true).leaf, Leaf::Review);
        // Managed turns see one section, not the whole skill or its links (D045).
        for (plan, rules) in [
            (
                plan,
                match expected {
                    Leaf::Implement => &["first real render", "redrawing it needs a reason"][..],
                    _ => &["original request and approved reference win"],
                },
            ),
            (
                TurnPlan::select(&task, true),
                &["`Spec` text counts as the request", "A missing table"],
            ),
        ] {
            let mut assignment = String::new();
            plan.instruct(&mut assignment).unwrap();
            for rule in rules {
                assert!(assignment.contains(rule), "{:?}: {rule}", plan.leaf);
            }
        }
    }
    task.consecutive_failures = 1;
    assert_eq!(TurnPlan::select(&task, false).leaf, Leaf::Debug);
    assert_eq!(TurnPlan::select(&task, true).leaf, Leaf::Review);
}
