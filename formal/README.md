# Chaldea formal model (D022)

A [Lean 4](https://lean-lang.org/) model of the `chal:run` coordinator state machine with machine-checked proofs of its safety invariants, and a trace checker that replays a delivered-message log against the model. Status: **APPROVED** under [D022](../docs/DECISIONS.md#d022--lean-as-the-default-formal-methods-tool). Lean is Chaldea's default formal-methods tool, and this model is its own use of it. It is not part of the installed package, the skills or any harness runtime, and installing Chaldea does not need Lean.

## What it covers

[`ChaldeaFormal/Run.lean`](ChaldeaFormal/Run.lean) models one coordinator: the phases of the [workflow stateDiagram](../docs/workflow.md#state-and-ownership), the disk gate (two fresh matching observations), required checks with failure signatures, review rounds, the worker report, merge authority and milestone identity. Each event carries its actual sender role. An event that is not allowed for that sender in the current state leaves the state unchanged.

Proved for every reachable state or transition (no `sorry`; only the standard axioms `propext`, `Quot.sound` and `Classical.choice`):

| Theorem | Invariant |
|---|---|
| `completion_sound` | Completion happens only through the coordinator, at `completionDecision`, when every required check, two fresh disk observations and the recorded worker report name the same revision and the final PASS covers it, directly or through a valid carry (three-party evidence). |
| `only_worker_reports` | Only the worker records a worker report; another role can at most clear it with a new milestone. |
| `merge_sound` | A merge happens only through the coordinator, with separately granted authority, on a revision that holds every required check and that the reviewer passed directly or that was validly carried from the passed revision. |
| `carry_sound`, `pass_only_from_reviewer` | A review is carried only from the revision the reviewer passed, with no overlap, an identical delta, opt-in and no security review needed. |
| `carry_needs_checks`, `no_checks_no_merge` | After a carry nothing merges until the coordinator records passing checks, which need two fresh observations of the candidate. |
| `carry_preserves_round` | A carry neither uses nor resets a review round. |
| `carry_from_origin` | However often a node is rebased, the carry starts from the reviewed revision. Naming the previous candidate drops the PASS. |
| `conflict_never_carries` | An overlap or a changed delta leaves no PASS. |
| `round_cap` | The review round never exceeds three. |
| `round_resets_only_with_new_milestone` | The round decreases only when a new milestone identity starts. |
| `authority_only_from_human`, `no_grant_no_merge` | Only the user grants merge authority; without a user grant anywhere in the trace nothing merges. |
| `verdict_needs_reviewer` | A verdict from any role except the independent reviewer is inert (no self-review). That the reviewer is read-only is not modeled. |
| `stale_round_ignored`, `stale_revision_ignored` | A verdict for another round or another revision is inert. |
| `worker_done_only_records` | A worker report only records the revision it names. It never moves the phase or supplies disk, check or review evidence. |
| `nonpass_needs_fresh_observations`, `failed_check_needs_fresh_observations`, `new_milestone_needs_fresh_observations`, `single_observation_not_stable` | After a non-PASS verdict, a failed check or a new milestone, the content must be observed twice afresh, even when the revision did not change. |
| `conditional_pass_not_final` | CONDITIONAL PASS never reaches the completion decision. |
| `escalation_reopens`, `capped_delivery_escalates` | Decisions F1 and F2 below. |
| `process_idem` ([`Trace.lean`](ChaldeaFormal/Trace.lean)) | Redelivery of the same delivery ID is inert (deduplication by ID, not subject). |

Non-vacuity: `example`s in `Run.lean` show that the happy path completes and does not complete without the worker report, that a granted merge merges the PASS revision, that three non-PASS verdicts escalate, and that one observation after REQUEST CHANGES does not reach revalidation. Each of twelve mutants, one rule broken per build, made at least one proof fail; a thirteenth, counting failures without their signature, passes the proofs but fails the `different-check-failures` fixture. Five more mutants of the carry rule (no disjointness, no delta check, any origin, old checks kept, round reset) each broke at least one theorem. The first mutation runs are recorded in [VERIFICATION](../docs/VERIFICATION.md#2026-12-09--d022-lean-model-of-chalrun-proposal).

## Deviations from the diagram and findings

Formalizing forced six decisions that the prose and diagram did not state. The owner adopted the model's reading of all six on 2026-12-09, and [workflow](../docs/workflow.md#state-and-ownership) now states them, so the diagram and the model agree.

- **F1. Escalation, new scope and the round.** A new scope decision after escalation is a new milestone identity with round 0 (`escalation_reopens`), and only the user makes it. Otherwise the round cap would leave the same milestone unable to complete.
- **F2. Content change after a round-3 PASS.** The changed head invalidates the PASS and no fourth verdict exists, so delivery escalates (`capped_delivery_escalates`). The user may continue with a new scope decision under F1.
- **F3. Machine-gate escalation.** Three consecutive required-check failures with the same failure signature escalate from `VerificationGate` or `Revalidation`; a different signature restarts the count.
- **F4. Local-only authority.** `Commit` and `PR` are one `Delivery` phase: an authorized commit and PR, or the fixed local snapshot the reviewer reads.
- **F5. Post-delivery content changes.** A content change in `Delivery`, `ReviewCycle` or `CompletionDecision` returns to `Revalidation`.
- **F6. Merge.** Merge is a separately authorized coordinator action at `CompletionDecision`.

## Trace checker

`chaldea-trace` replays each fixture in [`fixtures/`](fixtures) from the initial state and reports the first divergence: a new coordinator action (`dodReady`, `checks`, `deliver`, `merge`, `confirmComplete`, `queue`) that the model rejects, or a claimed phase the model contradicts. The report gives the 0-based position in `messages` and the delivery ID. The expected answers live separately in [`expected.json`](expected.json) and were written from the specification, not from checker output.

The 24 fixtures cover these ROADMAP cases:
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
- a new scope after escalation;
- a review carried over two rebases and merged after its checks;
- a carried candidate merged without checks, after an overlap, or from the previous candidate.

Stage-4 stale memory, scope confusion and duplicate Slack delivery are not modeled.

Fixture fields:
- top level: `description`, `messages`
- per message: `id` (delivery ID); `from` (`coordinator`, `worker`, `reviewer` or `human`); `ev` with its arguments (`rev`, `failure`, `round`, `verdict`, `more`; for `carry` also `origin`, `disjoint`, `sameDelta`, `optIn`, `securityFree`); an optional `claim` (the phase the coordinator reported)
- `checks` must carry `failure` explicitly: `null` when every required check passed, otherwise a failure signature number. A missing `failure` is an error, so a lossy log conversion cannot turn a failure into a pass.

Unknown keys are rejected. The fixtures are hand-written. Converting a real Orca or harness log into this format is the next step and is not done.

## Build and run

Requires [elan](https://github.com/leanprover/elan). Agents install or upgrade it to the latest release with the [Lean toolchain procedure](../docs/install.md#6-lean-toolchain); [`lean-toolchain`](lean-toolchain) pins the compiler, and elan downloads it on the first `lake build`.

```bash
cd formal
lake build                                                             # checks every proof and builds the checker
.lake/build/bin/chaldea-trace fixtures expected.json                   # coordinator fixtures (exit 0: match; 1: mismatch; 2: usage)
.lake/build/bin/chaldea-trace --runtime fixtures/runtime expected-runtime.json  # unattended runtime fixtures
.lake/build/bin/chaldea-trace --runtime-single /path/to/exported-trace.json     # replay one live-exported runtime trace
```

## Unattended runtime model (`Runtime.lean`, D032)

[`ChaldeaFormal/Runtime.lean`](ChaldeaFormal/Runtime.lean) models the optional single-host unattended run manager (Issue #9) alongside `Run.lean` without changing the pinned `chal:run` phase diagram or its fixtures. Proved invariants (no `sorry`, standard axioms only):

| Theorem | Invariant |
|---|---|
| `turns_within_budget`, `no_new_turn_at_budget_cap` | `turnsUsed` never exceeds `budgetMax`; once capped, no new outbox turn is scheduled. |
| `ack_implies_persisted`, `ack_requires_persisted` | Every ACKed delivery ID was persisted in `processedIds` before ACK. |
| `delivery_idempotent` | Redelivering an already persisted delivery ID is completely inert. |
| `epoch_monotonic`, `stale_epoch_*_ignored` | Restart increments `ownerEpoch`; stale-epoch manager actions are inert. |
| `single_writer_no_replace` | No second writer replaces an active writer on the worktree without a confirmed exit first. |
| `outbox_ids_unique`, `non_prepared_action_not_redispatched` | Action IDs are unique; `dispatchedUnknown`, `reconcileHold`, `confirmed`, or `failed` entries are never blindly re-dispatched. |
| `reviewer_never_writes`, `out_of_scope_write_denied` | Independent read-only reviewers and out-of-allowed-path writes cannot mutate `worktreeRev`. |
| `decisions_consolidated`, `independent_task_unblocked` | At most one open decision per blocked task; blocking one task leaves independent tasks untouched. |
| `no_turn_after_cancel` | Once cancelled by the user, the run stays cancelled and schedules or launches no new turn/writer. |
| `orca_close_not_cancel` | Closing Orca never cancels the run or mutates tasks, outbox, writer lock, budget, or epoch. |
| `done_implies_three_party`, `complete_run_requires_all_three_party`, `reject_decision_never_marks_done`, `completion_at_most_once` | Every `.done` task holds matching three-party evidence; rejecting a blocked decision yields `.rejected` (never `.done`) and blocks `completeRun`; the run completes at most once. |
| `held_task_cannot_schedule` | A task holding an unreconciled `dispatchedUnknown` or `reconcileHold` action cannot schedule another turn. |

[`ChaldeaFormal/RuntimeTrace.lean`](ChaldeaFormal/RuntimeTrace.lean) replays runtime fixtures in [`fixtures/runtime/`](fixtures/runtime) against [`expected-runtime.json`](expected-runtime.json) (13 cases covering normal unattended completion, restart fencing, duplicate delivery, crash-after-send hold, held-task reschedule blocking, consolidated permission gates with independent tasks, decision rejection blocking completion, review rework with USD budget exhaustion, reviewer/out-of-scope write denial, cancel/budget stops, ACK-before-persist rejection, and dual-writer rejection) and supports `--runtime-single` for real exported traces.

`chaldea-verify` does not need Lean. It checks only that the `workflow-diagram-sha256` line in `Run.lean` matches the current workflow diagram, so a diagram change cannot silently leave the model behind. Prose outside the diagram, such as the three-round cap in "Review convergence and cap", and the model's own constants are not covered by that hash. The CI job `formal` in [`verify.yml`](../.github/workflows/verify.yml) runs `lake build`, fails on a `sorry` warning and replays every fixture.

[`Install.lean`](ChaldeaFormal/Install.lean) models conditional replacement and no-replace state moves. It checks read-only comparison, shared-lock fencing, backup requirements and preservation of concurrent changes. Native filesystem tests separately exercise the OS primitives; the proofs do not model filesystem races or symlink resolution.

[`Launch.lean`](ChaldeaFormal/Launch.lean) also models write-policy selection: reviewers and empty scopes are read-only, and a native policy that cannot represent the requested scope must not silently fall back to post-turn auditing. This does not prove the CLI's path matching or enforcement.

## Limits

- Revision identity (head SHA plus dirty hash) is a number, and the required checks include required CI as one result.
- Whether trunk overlaps a node and whether two deltas are equal are inputs to a carry. `trunk check` establishes them; Rust tests cover that, not these proofs.
- One coordinator and one task at a time. The task DAG, worker concurrency, Slack, memory and installation are not modeled. Three-party evidence is the worker report, the coordinator's disk observations and checks, and the reviewer verdict, each reduced to the revision it names.
- The checker sees only what the log records. A save the coordinator never observed leaves no event, so the model cannot detect it; `delayed-save` covers a save that was observed and then ignored.
- Re-review of an unchanged revision is allowed after two fresh observations, as needed when a finding is rebutted as a false positive in `review-triage`. The model does not check that a requested repair actually changed content.
- The proofs show that the rules are consistent and enforce these invariants. They say nothing about whether an agent follows them; that remains the job of three-party verification, review and `review-eval`.
