---
name: review-eval
description: "Evaluate reviews, instruction ablations and handoff quality or resume cost on matched cases. Separate labels from blinded inputs and run only within approved budgets."
metadata: {"version": "0.30.0"}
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

For the source package's fixed E01–E12 cases, `chaldea-experiments --mode score-ablation` scores previously judged A/B/C triples offline, not resume quartets. See the source workflow's “Instruction ablation” protocol. Scoring grants no execution authority.

Use only on an explicit request with an approved budget, as a separate evaluation task; never run it automatically inside `chal:run`. It adds no runtime, hook, reviewer, round, or authority, and deletes text only through the normal reviewed change path.

1. **Inventory and triage.** List agent-read unstructured text (`AGENTS.md`, rules, skills, architecture/spec Markdown) with UTF-8 byte sizes. Classify each claim: (a) repeats code or types: delete; (b) mechanically enforceable: convert to architecture, a type, a lint, or a test first, then delete the prose; (c) irreducible judgment: keep as a candidate only if concise.
2. **Pre-register the pruning rule** in the evaluation record before any run: the objective score, runs per condition, and keep margin (for example, the larger text set's median must beat the smaller set by an agreed margin). Ties and differences inside the observed noise range delete the larger text set. Do not change the rule after seeing results.
3. **Isolated A / B / C conditions** on clean commits that differ only in the text under test: A full current instructions and skills; B domain-only instructions; C minimal root instructions with zero skills or extra docs. Run fresh, isolated trials per condition (at least three, more when variance demands) on one or two representative real tasks with objective rubrics and stress tests.
4. **Transcript audit.** Separate files actually opened, files passively injected into the system prompt, and files never opened. Injected text still costs context and can leak answers; record both.
5. **Blind judging.** A separate judge model plus automated probe tests score stripped diffs (branch names, SHAs, memos removed) and built artifacts only, never the condition label.
6. **Scorecard and promotion.** Report per-condition scores, never-opened docs and skills, and where extra text helped or hurt. Delete everything that fails the pre-registered rule. Promote recurring failure modes into tests or lints, not new prose.

**Two-track safety invariants.** Same-revision PASS, read-only review, the three-round cap, no unauthorized merge/install/send, and secret boundaries are never deleted merely because one or two happy-path tasks did not trigger them. Verify them with adversarial failure-mode probes from the roadmap's Stage 4 corpus, or move them into mechanical harness/CI checks first; until then they stay.

## Reporting and limitations

If executed, report case results, observed aggregates, uncertainty, label limits, and reproduction conditions. Otherwise state "evaluation design/case collection only; quality not measured." External team results, proposals, or added prompts alone do not establish Chaldea quality/speed/cost improvement or justify fewer human approvals. Small-fixture success does not establish actual PR/harness end-to-end success.

Apply only approved improvements to existing skills/tests/criteria; do not lower verification criteria to improve scores. Return `context_end` and follow-up decisions to the coordinator. Evaluation results grant no automatic merge/deployment/privilege promotion; retain separate approval boundaries.
