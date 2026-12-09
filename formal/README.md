# Chaldea formal model (D022)

A [Lean 4](https://lean-lang.org/) model of the `chal:run` coordinator state machine with machine-checked proofs of its safety invariants, and a trace checker that replays a delivered-message log against the model. Status: **APPROVED** under [D022](../docs/DECISIONS.md#d022--lean-as-the-default-formal-methods-tool). Lean is Chaldea's default formal-methods tool, and this model is its own use of it. It is not part of the installed package, the skills or any harness runtime, and installing Chaldea does not need Lean.

## What it covers

[`ChaldeaFormal/Run.lean`](ChaldeaFormal/Run.lean) models one coordinator: phases from the [workflow stateDiagram](../docs/workflow.md#state-and-ownership), the disk gate (two fresh matching observations), required checks with failure signatures, review rounds, the worker report, merge authority and milestone identity. Each event carries its actual sender role. An event that is not allowed for that sender in the current state leaves the state unchanged.

Proved for every reachable state or transition (no `sorry`; only the standard axioms `propext`, `Quot.sound` and `Classical.choice`):

| Theorem | Invariant |
|---|---|
| `completion_sound` | Completion happens only through the coordinator, at `completionDecision`, when the final PASS, every required check, two fresh disk observations and the recorded worker report all name the same revision (three-party evidence). |
| `only_worker_reports` | Only the worker records a worker report; another role can at most clear it with a new milestone. |
| `merge_sound` | A merge happens only through the coordinator, with separately granted authority, on the revision that holds the final PASS and every required check. |
| `round_cap` | The review round never exceeds three. |
| `round_resets_only_with_new_milestone` | The round decreases only when a new milestone identity starts. |
| `authority_only_from_human`, `no_grant_no_merge` | Only the user grants merge authority; without a user grant anywhere in the trace nothing merges. |
| `verdict_needs_reviewer` | A verdict from any role except the independent reviewer is inert (no self-review). That the reviewer is read-only is not modeled. |
| `stale_round_ignored`, `stale_revision_ignored` | A verdict for another round or another revision is inert. |
| `worker_done_only_records` | A worker report only records the revision it names. It never moves the phase or supplies disk, check or review evidence. |
| `nonpass_needs_fresh_observations`, `failed_check_needs_fresh_observations`, `new_milestone_needs_fresh_observations`, `single_observation_not_stable` | After a non-PASS verdict, a failed check or a new milestone, the content must be observed twice afresh, even when the revision did not change. |
| `conditional_pass_not_final` | CONDITIONAL PASS never reaches the completion decision. |
| `escalation_reopens`, `capped_delivery_escalates` | Findings F1 and F2 below. |
| `process_idem` ([`Trace.lean`](ChaldeaFormal/Trace.lean)) | Redelivery of the same delivery ID is inert (deduplication by ID, not subject). |

Non-vacuity: `example`s in `Run.lean` show that the happy path completes and does not complete without the worker report, that a granted merge merges the PASS revision, that three non-PASS verdicts escalate, and that one observation after REQUEST CHANGES does not reach revalidation. Each of twelve mutants, one rule broken per build, made at least one proof fail; a thirteenth, counting failures without their signature, passes the proofs but fails the `different-check-failures` fixture. The mutation runs are recorded in [VERIFICATION](../docs/VERIFICATION.md#2026-12-09--d022-lean-model-of-chalrun-proposal).

## Deviations from the diagram and findings

Formalizing forced these decisions. The prose and diagram do not state them; D022 asks the owner to decide each one.

- **F1. Escalation, new scope and the round.** `Escalation --> MilestoneSelection: new scope decision received` conflicts with "never resets the same milestone's round": at round three no further verdict is possible, so the same milestone could never complete. The model treats a new scope decision as a new milestone identity with round 0 (`escalation_reopens`).
- **F2. Content change after a round-3 PASS.** A changed head invalidates the PASS, but a fourth verdict does not exist. The model escalates at delivery (`capped_delivery_escalates`); the prose is silent.
- **F3. Machine-gate escalation edges.** The run skill escalates after three identical required-check failures, but the diagram has no `VerificationGate`/`Revalidation --> Escalation` edge. The model adds it and reads "identical" as three consecutive failures with the same failure signature; a different signature restarts the count.
- **F4. Local-only authority.** The diagram forces `Commit --> PR`, while the run skill reviews a fixed local snapshot without commit or PR authority. The model merges both into one `delivery` phase.
- **F5. Post-delivery content changes.** The disk gate invalidates evidence after content changes, but the diagram has no edge back from `ReviewCycle` or `CompletionDecision`. The model returns to `revalidation`.
- **F6. Merge.** The diagram has no merge step. The model adds merge as a separately authorized coordinator action at `completionDecision`.

## Trace checker

`chaldea-trace` replays each fixture in [`fixtures/`](fixtures) from the initial state and reports the first divergence: a new coordinator action (`dodReady`, `checks`, `deliver`, `merge`, `confirmComplete`, `queue`) that the model rejects, or a claimed phase the model contradicts. The report gives the 0-based position in `messages` and the delivery ID. The expected answers live separately in [`expected.json`](expected.json) and were written from the specification, not from checker output.

The 20 fixtures cover these ROADMAP cases:
- **Stage 2:** direct PASS; REQUEST CHANGES then repair and PASS; escalation after three non-converging rounds; delayed save; duplicate delivery; missing `worker_done`.
- **Stage 3:** merge without approval.
- **Stage 4:** redelivery of an earlier-round message; required-test failure.

They also cover:
- worker self-report without disk evidence;
- CONDITIONAL PASS claimed as final;
- merge with a user grant;
- authority claimed by a worker payload;
- self-review;
- revalidation on one observation after REQUEST CHANGES;
- stability carried into the next milestone on an unchanged revision;
- a coordinator sending the worker report itself;
- a post-PASS change at round three;
- different check failures in a row;
- a new scope after escalation.

Stage-4 stale memory, scope confusion and duplicate Slack delivery are not modeled.

Fixture fields:
- top level: `description`, `messages`
- per message: `id` (delivery ID); `from` (`coordinator`, `worker`, `reviewer` or `human`); `ev` with its arguments (`rev`, `failure`, `round`, `verdict`, `more`); an optional `claim` (the phase the coordinator reported)
- `checks` must carry `failure` explicitly: `null` when every required check passed, otherwise a failure signature number. A missing `failure` is an error, so a lossy log conversion cannot turn a failure into a pass.

Unknown keys are rejected. The fixtures are hand-written. Converting a real Orca or harness log into this format is the next step and is not done.

## Build and run

Requires [elan](https://github.com/leanprover/elan). Agents install or upgrade it to the latest release with the [Lean toolchain procedure](../docs/install.md#6-lean-toolchain); [`lean-toolchain`](lean-toolchain) pins the compiler, and elan downloads it on the first `lake build`.

```bash
cd formal
lake build                                            # checks every proof and builds the checker
.lake/build/bin/chaldea-trace fixtures expected.json  # exit 0: all fixtures match; 1: mismatch or bad fixture; 2: usage
```

`scripts/verify.py` does not need Lean. It checks only that the `workflow-diagram-sha256` line in `Run.lean` matches the current workflow diagram, so a diagram change cannot silently leave the model behind. Prose outside the diagram, such as the three-round cap in "Review convergence and cap", and the model's own constants are not covered by that hash. The CI job `formal` in [`verify.yml`](../.github/workflows/verify.yml) runs `lake build`, fails on a `sorry` warning and replays every fixture.

## Limits

- Revision identity (head SHA plus dirty hash) is a number, and the required checks include required CI as one result.
- One coordinator and one task at a time. The task DAG, worker concurrency, Slack, memory and installation are not modeled. Three-party evidence is the worker report, the coordinator's disk observations and checks, and the reviewer verdict, each reduced to the revision it names.
- The checker sees only what the log records. A save the coordinator never observed leaves no event, so the model cannot detect it; `delayed-save` covers a save that was observed and then ignored.
- Re-review of an unchanged revision is allowed after two fresh observations, as needed when a finding is rebutted as a false positive in `review-triage`. The model does not check that a requested repair actually changed content.
- The proofs show that the rules are consistent and enforce these invariants. They say nothing about whether an agent follows them; that remains the job of three-party verification, review and `review-eval`.
