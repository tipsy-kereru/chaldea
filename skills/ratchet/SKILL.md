---
name: ratchet
description: "Run verification-first pre-review dossiers (Feature Map, mechanical/UI/VLM gates, session hygiene) and ratchet recurring review defects into executable constraints with defect fixtures and backward prose pruning."
metadata: {"version": "0.45.0"}
---
<!-- chaldea:managed-skill:v1 -->

# Verification-first review automation and constraint ratchet

Logical `chal:ratchet`; native `/chal:ratchet`; portable `chal-ratchet`. Accept English and Korean; reply in the requested language or that of the request. Preserve machine fields, finding IDs, and evidence references.

Read [context](../context/SKILL.md), reusing a valid same-task record or establishing one once. Inherit actual caller/role/authority/task/dispatch/run/round. Queries, findings, and memory grant no write, install, commit, or merge authority. This leaf owns no queue or review round; [run](../run/SKILL.md) remains the sole workflow owner and [review](../review/SKILL.md) remains the sole independent read-only verdict issuer.

## Two strictly separated modes

| Mode | Authority | Purpose |
|---|---|---|
| **Mode A: `dossier` (Pre-review gate)** | Read-only (executes checks only via authorized [verify](../verify/SKILL.md)) | Assemble one same-revision Review Dossier before independent review so mechanical, UI-focus, and session-hygiene failures bounce back to the worker without consuming a review round. |
| **Mode B: `ratchet` (Constraint promotion)** | Write-authorized only, within explicit `allowed_paths` | Turn blocking or recurring defects from [review-triage](../review-triage/SKILL.md) and project-local failure history into executable checks on the correction ladder, prove rejection via a defect fixture, and prune redundant prose. |

Read-only callers and reviewers inspect supplied Mode A receipts only; they never launch verification, edit files, write rules, or commit.

## Mode A — Pre-review verification dossier

Run after implementation and [verify](../verify/SKILL.md), before assigning [review](../review/SKILL.md):

1. **Pin candidate and run mechanical gates.** With an approved external profile use `chaldea-runtime --state-dir STATE verify --worktree . --profile ABSOLUTE_EXTERNAL_APPROVAL --dossier --run-id ID --json`. Match the absolute private `STATE` and `ID` to the trusted launch receipt. Omit both only for standalone verification without a run; unobserved sessions are not exit evidence. Without a profile assemble the same fields from verified local checks. A protected comparison lacking the original baseline is BLOCKED, not clean; use the managed verification evidence.
2. **Answer the three review questions from same-revision evidence:**
   - **State changed as intended:** required builds, types, tests, API/CLI/persistence-reopen assertions, and protected-criteria checks (`criteria` guard: no unapproved test deletion, suppression, lowered threshold, or forbidden import).
   - **User saw the right result:** for UI changes, non-interruptive frames (`before`/`after`/`reopen`) and isolated local VLM rubric receipts (`visual.json`) with validated `frame_refs`; mark `na` when no visual surface changed.
   - **User and invariants undisturbed:** continuous focus continuity (`focus.json`: zero focus steal, zero wrong-window delivery, zero foreground retry) and session hygiene (`chaldea-runtime --state-dir STATE session check --run-id ID --json` reports zero open completed or unconfirmed sessions).
3. **Check Feature Map coverage.** Compare changed paths against Feature Map entries. Flag unmapped behavior files as explicit focus items for independent review rather than silently waiving coverage.
4. **Decide pre-review transition:**
   - **`BOUNCE_TO_WORKER`:** mechanical check failure, weakened criteria, forbidden import, focus steal/wrong window, verified visual defect, or open completed worker session. Return bounded rule/category and validated relative paths to the worker; do **not** spend an independent review round.
   - **`BLOCKED`:** missing/stale evidence, unreliable focus observer, unavailable driver/permission/local model, unknown `frame_refs`, or inconclusive VLM assessment. Preserve known failures and escalate/route disagreements to [review](../review/SKILL.md) without auto-pass.
   - **`READY_FOR_REVIEW`:** attach the dossier to the [review](../review/SKILL.md) brief so the reviewer focuses on semantics, edge cases, unmapped coverage, and trust boundaries instead of re-deriving mechanical facts.

## Mode B — Executable constraint ratchet

Invoke only with explicit write scope after [review-triage](../review-triage/SKILL.md) records `proposed` promotions or when project-local failure history identifies recurring causes (ranked by distinct tasks, never retry volume):

1. **Select the highest effective rung (Lauren Tan / D018 ladder):**
   1. Architecture or API boundary that makes the mistake impossible.
   2. Type-system constraint.
   3. Actionable static/lint check whose error message names the root-cause fix, not only the violation.
   4. Regression, property, Feature Map, or non-interruptive UI verification test.
   5. Concise prose rule only when no mechanical rung can express the judgment call.
2. **Block new occurrences before cleaning old ones.** Land the check first, then clean up existing occurrences inside approved scope or record remaining legacy debt explicitly.
3. **Prove rejection with a defect fixture.** Demonstrate that the new check fails nonzero on a minimal reproducing defect fixture and passes on the fixed candidate. A rule never tested against a failing fixture is unverified.
4. **Prune redundant prose backward (D021).** Once a mechanical check rejects the defect class, propose removing duplicated prose from project rules/guides. Never remove safety or authority invariants without mechanical coverage, adversarial probes, and a separate [review-eval](../review-eval/SKILL.md) decision.

## Output and return

Return the Review Dossier JSON (Mode A) or the Ratchet report (Mode B: source finding/cause IDs, chosen rung, added check, defect-fixture failure evidence, pass evidence, cleaned/remaining occurrences, prose pruning candidates, and `context_end`). Neither mode grants commit, push, PR, install, or merge authority; return transitions to [run](../run/SKILL.md).
