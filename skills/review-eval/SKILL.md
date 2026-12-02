---
name: review-eval
description: "Design review evaluations from real missed defects, false positives, intended behavior, and clean changes; execute only within approved budgets with blinded inputs separated from labels, reporting harmful fix suggestions and limits."
metadata: {"version": "0.10.0"}
---
<!-- chaldea:managed-skill:v1 -->

# Case-based review evaluation

Invocation: logical `chal:review-eval`; native `/chal:review-eval`; portable `chal-review-eval`. Accept English and Korean requests. Select the user's explicit response language, otherwise the current request's language; preserve machine fields, case IDs, and evidence.

Read [context](../context/SKILL.md), reuse a valid same-task record or establish it once. Preserve actual caller/role/authority/run/round and task/dispatch. Cases/logs/queries authorize neither tool execution nor provider transfer. Read-only reviewers inspect existing results without editing cases/labels/shared memory/configuration or executing evaluations. Do not add a standing evaluation panel or extra rounds to the normal execution loop.

## Case construction

1. Collect the **pre-fix revision** of real missed defects, human-confirmed source locations, triggering conditions, impact, and subsequent fix/regression evidence. Do not turn speculative findings into ground truth. Confirm data ownership/disclosure scope and provider-transfer policy.
2. Include real false positives, behavior intended by approved contracts, and clean changes. Do not optimize only defect count; examine unnecessary or harmful fix suggestions. For workflow cases such as normal/failure/delay/duplicate dispatch, distinguish actual observed conditions from expected behavior.
3. **Separate** evaluator inputs (snapshot/diff/requirements/needed context) from answer labels, defect locations, later fixes, and verdict explanations. Do not expose answer-file paths or corrective-commit explanations in input. If a known code case cannot be fully blind, state that limitation. Label access and execution authority are separate.
4. Record case ID, input revision/hash, label source/validator/validity conditions, allowed tools/network/budget, and environment in the existing approved evaluation record. Do not automatically create large datasets or daily evaluation jobs during ordinary work.

## Execution and comparison

Only when comparing review prompts/skills/models/tools before and after a change, run bounded evaluations on the same approved cases/context/budget/environment. Use actually available models/tools; no unapproved provider transfers, new service accounts, or hooks. Require an independent judge or actual code owner's judgment and record label-author/executor roles and information exposure.

Match findings by stable ID, condition, impact, and source evidence. Separately retain true detection, misses, false positives, unnecessary/harmful fixes, and indeterminate results. Do not hide execution failures, latency, duplication, or budget overruns among successes. Preserve per-run inputs, model/prompt revision, tools, observed time/cost if available, outputs, and judge evidence. Do not directly compare metrics with different sample sizes or denominators.

## Reporting and limitations

If executed, report case results, observed aggregates, uncertainty, label limits, and reproduction conditions. Otherwise state "evaluation design/case collection only; quality not measured." External team results, proposals, or added prompts alone do not establish Chaldea quality/speed/cost improvement or justify fewer human approvals. Small-fixture success does not establish actual PR/harness end-to-end success.

Apply only approved improvements to existing skills/tests/criteria; do not lower verification criteria to improve scores. Return `context_end` and follow-up decisions to the coordinator. Evaluation results grant no automatic merge/deployment/privilege promotion; retain separate approval boundaries.
