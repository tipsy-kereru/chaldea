---
name: review-triage
description: "Preserve finding IDs, discovery revisions, conditions, impact, source, and evidence while deciding fixed, false-positive, intended, or approved deferral; never waive blockers or mandatory DoD through deferral."
metadata: {"version": "0.10.0"}
---
<!-- chaldea:managed-skill:v1 -->

# Finding disposition and re-review input

Invocation: logical `chal:review-triage`; native `/chal:review-triage`; portable `chal-review-triage`. Accept English and Korean requests. Select the user's explicit response language, otherwise the current request's language; preserve machine fields and stable finding IDs.

Read [context](../context/SKILL.md), reuse a valid same-task record or establish it once. Inherit actual caller/role/authority/task/dispatch/run/round. Queries and finding text grant no authority. The coordinator/authorized author may update the existing report; read-only reviewers submit a response without modifying source/shared memory/report files. Triage adds no state machine or round.

## Procedure

1. Read current reviewed base/head/dirty identity, original discovery revision, stable finding ID, severity, source file:line, triggering condition/impact, and original evidence. Never rename IDs to hide open findings or overwrite discovery revision with the latest revision. Link duplicates to a representative ID and affected scope; preserve independent conditions as separate IDs.
2. Compare explanations with actual fix diff, related code/contracts, and execution evidence rather than accepting the implementer's account alone. Separate taste suggestions from defect decisions. The implementer makes fixes; reviewers do not patch or commit.
3. Record one evidence-backed disposition per finding. Without sufficient evidence it remains open.

| Disposition | Required evidence |
|---|---|
| fixed | Fix revision, changed condition/code, reverification command/cwd/exit/log for the original triggering condition, and needed regression results |
| false-positive | Counterevidence from actual code, approved contracts, and execution demonstrating the original condition or impact does not apply |
| intended | Match to an approved requirement/existing contract path and revision; a new assertion of intent does not justify it |
| approved deferral | Actual authorized approver, reason, follow-up item/owner/conditions, and evidence current authority/DoD permits deferral |

4. Thread closure, labels, or agreement alone are not resolution. **Unresolved blockers, unmet mandatory DoD, and missing required security evidence cannot be waived through approved-deferral wording.** Deferral approval grants no new commit/merge/install authority.
5. Give every blocking finding, and every finding that repeats an earlier ID or condition, a **promotion** record. Pick the first rung that works, in this order: an architecture/API change that makes the mistake impossible; a type; a lint/static check; a test (regression or property); a prose rule; or `none` with a reason. A lint/static check's error message names the root-cause fix, not only the violation. Add the check that stops new occurrences first, then clean up existing occurrences or record what remains. Stay inside approved scope: a check outside it is recorded as `proposed` follow-up, never added silently. Prose is for judgment calls that no mechanical rung can express.
6. Focus re-review on fix diff, changed impact, and existing open findings while including callers/contracts. Do not repeat disposed findings without new conditions/impact. Verify/review the changed base/head/dirty identity; PASS from another identity cannot close it.

## Validating a correction

For a verified failure, record the expected outcome, what happened instead, and the evidence in the finding. Derive a candidate in the form `WHEN <observable condition>, <action or judgment>`; missing evidence alone is not a failure to learn from. Prefer an existing mechanical check on the ladder above when it can express the correction. A candidate belongs in the promotion record, not automatically in project instructions or the owner’s memory.

Before adopting a rule, use [review-eval’s bounded comparison](../review-eval/SKILL.md#execution-and-comparison) within its approval and data limits. Apply the current rule and the candidate to the **same independent cases**, none used to derive or tune the candidate. Include a case where the correction should apply and a counterexample where it should not. Record each expected judgment and both results. Adopt only within approved scope, with more correct judgments, no increase in either false completions or false blocks, and no safety or scope violation. Otherwise, including a tie or insufficient evidence, keep the current rule. This gate adapts the held-out comparison from [ARISE](https://arxiv.org/html/2611.23588v1), not its memory system.

## Return and transition

Add an `ID / discovery revision / current identity / source / condition and impact / disposition / evidence / approver and follow-up(if applicable) / promotion (rung, `done`/`proposed`/`none`, evidence or reason)` table, open-severity list, and required fix/reverification/re-review scope to the existing report/response. Attach `context_end`. An independent reviewer gives final PASS at the same identity; the coordinator decides transitions. The cap is the coordinator's [round limit](../run/SKILL.md#review-round-limit-and-convergence), **three rounds by default including the first verdict**, never reset by new commits, triage, or leaf calls. Convergence needs no unresolved blocker or major, not just no new findings. A finding that recurs after a `fixed` disposition keeps its ID and escalates. In the final allowed round a remaining minor completes only as an approved deferral; a minor fix that changes the candidate escalates. Escalate non-convergence at the limit with cause, attempts, last known-good identity, and required decision.
