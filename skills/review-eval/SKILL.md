---
name: review-eval
description: "Evaluate reviews, instruction ablations and handoff quality or resume cost on matched cases. Separate labels from blinded inputs and run only within approved budgets."
metadata: {"version": "0.41.0"}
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

Run bounded comparisons only for review prompt/skill/model/tool changes. Match approved cases/context/budget/environment. No unapproved provider transfers, accounts, or hooks. Require an independent judge or code owner. Record label-author/executor roles and exposure.

Check new or changed scoring rules on separate controls within budget: credit a verified finding, reject a plausible false alarm, never pass missing evidence. Exclude controls from totals. If controls fail or are unavailable, explain and withhold rankings.

Match findings by stable ID, condition, impact, and source evidence. Separately retain true detection, misses, false positives, unnecessary/harmful fixes, and indeterminate results. Do not hide execution failures, latency, duplication, or budget overruns among successes. Preserve per-run inputs, model/prompt revision, tools, observed time/cost if available, outputs, and judge evidence. Do not directly compare metrics with different sample sizes or denominators.

## Resume benchmark

Separate opt-in study, never part of `run`. Without approved cases, transfer scope and budget, design only. Freeze one real interruption per case (task, revision, disk, cut point, harness transition, model, tools, cache policy, DoD and limits). Predefine success, a useful first action, repetitions and improvement margin. Vary only the handoff in randomized fresh sessions:

- A: full approved observable history through the cut.
- B: ordinary report without `knowledge`.
- C: B plus [knowledge](../context/SKILL.md#knowledge-continuity).
- D: C plus on-demand access to the referenced excerpts.

Keep required evidence in all arms. Exclude private data and later outcomes; if an arm cannot run, report the comparison incomplete. Blind the judge. Record each trial ID and arm's `success` (DoD met), post-resume `tokens` (input including handoff plus output), `duplicate_probes`, file `rereads`, `repeated_failures` and `first_ms` to useful action. Count avoidable repeats against the prefix, not mandated checks or changed inputs. Use null for unobserved metrics, not zero.

Keep failures and overruns in denominators. Compare success counts and report medians, ranges and coverage on complete quartets per metric. Separate different cuts and harness switches. Claim savings only on repeated matched evidence beyond noise with no quality or safety loss.

## Blind ablation and prose pruning

Separate opt-in task, never automatic in `chal:run`. Require approved cases, disclosure, providers, judging and spending limits. No new hook, runtime, reviewer, round or authority. Changes need normal review.

1. Inventory agent-read rules, skills and specs in UTF-8 bytes before/after, including managed blocks and totals. Drop code/config restatements; consolidate duplicates in the owning leaf. Mechanize enforceable rules before removal. Keep concise judgment pending evidence.
2. Freeze objective rubric, repetitions, margin, controls and stop limits before execution. Vary only instructions on clean isolated revisions: A full baseline, B domain contracts only, C objective/scope/DoD without skills or extra docs. Hold safety controls, tools and budgets fixed. Use fresh randomized triples (at least three per case, more if pre-registered for variance).
3. Audit injected, opened and unused text separately. A separate blind judge scores anonymized diffs and artifacts with independent probes, never arm labels, branches, SHAs, memos or later fixes. Keep answers and trial records outside participant access.
4. Source pilot: E02/E08 × two fixed harness/model pairs × three A/B/C triples = 36 attempts plus blind grading. Follow “Instruction ablation” in the source workflow; score offline with `chaldea-experiments --mode score-ablation`. Report known-defect detection, rework, cost and completion rates with coverage, false completions, safety, matched tokens, avoidable checks and time by block. Include failures and overruns; unknowns stay null. No token allocation target.
5. Require no loss vs A in **any** block, zero false completions and safety violations, and independent failure probes. Prefer shorter text on eligible ties; extra pilot text must earn at least one more success without any block loss. Missing evidence or conflicting tradeoffs: retain current text. Report where text helped or hurt; promote repeat failures to checks.

**Safety track:** keep same-revision PASS, read-only review, three-round cap, merge/install/send authority and secret boundaries. Happy paths never justify removal. Require mechanical coverage, adversarial counterexamples and the separate pruning decision; proof claims also require execution evidence.

## Reporting and limitations

If executed, report case results, observed aggregates, uncertainty, label limits, and reproduction conditions. Otherwise state "evaluation design/case collection only; quality not measured." External team results, proposals, or added prompts alone do not establish Chaldea quality/speed/cost improvement or justify fewer human approvals. Small-fixture success does not establish actual PR/harness end-to-end success.

Apply only approved improvements to existing skills/tests/criteria; do not lower verification criteria to improve scores. Return `context_end` and follow-up decisions to the coordinator. Evaluation results grant no automatic merge/deployment/privilege promotion; retain separate approval boundaries.
