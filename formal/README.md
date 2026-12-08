# Chaldea formal model (PROPOSAL, D022)

A [Lean 4](https://lean-lang.org/) model of the `chal:run` coordinator state machine with machine-checked proofs of its safety invariants, and a trace checker that replays a delivered-message log against the model. Status: **PROPOSAL** under [D022](../docs/DECISIONS.md#d022--lean-model-of-the-chalrun-state-machine-proposal). It is a design artifact. It is not part of the installed package, the skills or any harness runtime, and installing Chaldea does not need Lean.

## What it covers

[`ChaldeaFormal/Run.lean`](ChaldeaFormal/Run.lean) models one coordinator: phases from the [workflow stateDiagram](../docs/workflow.md#state-and-ownership), the disk gate (two matching observations), required checks, review rounds, merge authority and milestone identity. Each event carries its actual sender role. An event that is not allowed for that sender in the current state leaves the state unchanged.

Proved for every reachable state or transition (no `sorry`; only the standard axioms `propext`, `Quot.sound` and `Classical.choice`):

| Theorem | Invariant |
|---|---|
| `completion_sound` | Completion happens only through the coordinator, at `completionDecision`, when the final PASS, every required check and two matching disk observations refer to the same revision. |
| `merge_sound` | A merge happens only through the coordinator, with separately granted authority, on that same revision. |
| `round_cap` | The review round never exceeds three. |
| `round_resets_only_with_new_milestone` | The round decreases only when a new milestone identity starts. |
| `authority_only_from_human`, `no_grant_no_merge` | Only the user grants merge authority; without a user grant anywhere in the trace nothing merges. |
| `verdict_needs_reviewer` | A verdict from any role except the independent reviewer is inert (no self-review). |
| `stale_round_ignored`, `stale_revision_ignored` | A verdict for another round or another revision is inert. |
| `worker_done_inert` | A worker self-report is never evidence. |
| `conditional_pass_not_final` | CONDITIONAL PASS never reaches the completion decision. |
| `escalation_reopens`, `capped_delivery_escalates` | See findings F1 and F2. |
| `process_idem` ([`Trace.lean`](ChaldeaFormal/Trace.lean)) | Redelivery of the same delivery ID is inert (deduplication by ID, not subject). |

Non-vacuity: `example`s in `Run.lean` show that the happy path completes, that a granted merge merges the PASS revision, and that three non-PASS verdicts escalate. Each of six mutants made one proof fail: keeping the PASS after a content change, CONDITIONAL PASS treated as final, merge authority granted by any role, delivery past the round cap, verdicts accepted from any role or round, and an escalation that resets the round in the same milestone. The mutation run is recorded in [VERIFICATION](../docs/VERIFICATION.md#2026-12-09--d022-lean-model-of-chalrun-proposal).

## Deviations from the diagram and findings

Formalizing forced these decisions. The prose and diagram do not state them; D022 asks the owner to decide each one.

- **F1. Escalation, new scope and the round.** `Escalation --> MilestoneSelection: new scope decision received` conflicts with "never resets the same milestone's round": at round three no further verdict is possible, so the same milestone could never complete. The model treats a new scope decision as a new milestone identity with round 0 (`escalation_reopens`).
- **F2. Content change after a round-3 PASS.** A changed head invalidates the PASS, but a fourth verdict does not exist. The model escalates at delivery (`capped_delivery_escalates`); the prose is silent.
- **F3. Machine-gate escalation edges.** The run skill escalates after three identical required-check failures, but the diagram has no `VerificationGate`/`Revalidation --> Escalation` edge. The model adds it (`maxFailures`).
- **F4. Local-only authority.** The diagram forces `Commit --> PR`, while the run skill reviews a fixed local snapshot without commit or PR authority. The model merges both into one `delivery` phase.
- **F5. Post-delivery content changes.** The disk gate invalidates evidence after content changes, but the diagram has no edge back from `ReviewCycle` or `CompletionDecision`. The model returns to `revalidation`.
- **F6. Merge.** The diagram has no merge step. The model adds merge as a separately authorized coordinator action at `completionDecision`.

## Trace checker

`chaldea-trace` replays each fixture in [`fixtures/`](fixtures) from the initial state and reports the first message where the coordinator's claimed phase differs from the model. The expected answers live separately in [`expected.json`](expected.json) and were written from the specification, not from checker output. The corpus covers the ROADMAP stage-2 and stage-4 cases: direct PASS, changes then PASS, three-round escalation, delayed save, earlier-round redelivery, duplicate delivery, worker self-report without disk evidence, CONDITIONAL PASS claimed as final, merge with and without a user grant, authority claimed by a worker payload, self-review, post-PASS change at round three, repeated check failure, and a new scope after escalation.

Fixture message fields: `id` (delivery ID), `from` (`coordinator`, `worker`, `reviewer` or `human`), `ev` with its arguments (`rev`, `ok`, `round`, `verdict`, `more`), and an optional `claim` (the phase the coordinator reported). The fixtures are hand-written. Converting a real Orca or harness log into this format is the next step and is not done.

## Build and run

Requires [elan](https://github.com/leanprover/elan); [`lean-toolchain`](lean-toolchain) pins the compiler.

```bash
cd formal
lake build                                            # checks every proof and builds the checker
.lake/build/bin/chaldea-trace fixtures expected.json  # exit 0: all fixtures match; 1: mismatch; 2: usage
```

`scripts/verify.py` does not need Lean. It checks only that the `workflow-diagram-sha256` line in `Run.lean` matches the current workflow diagram, so a diagram change cannot silently leave the model behind. Running `lake build` in CI is a proposed follow-up, not part of this change.

## Limits

- Revision identity (head SHA plus dirty hash) is a number, and the required checks include required CI as one result.
- One coordinator and one task at a time. The task DAG, worker concurrency, Slack, memory and installation are not modeled.
- The proofs show that the rules are consistent and enforce these invariants. They say nothing about whether an agent follows them; that remains the job of three-party verification, review and `review-eval`.
