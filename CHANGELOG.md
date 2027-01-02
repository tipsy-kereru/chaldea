# Changelog

## Unreleased

- New stable version tags publish verified Linux, Windows and macOS packages, runtime archives and SHA-256 checksums to GitHub Releases.

## 0.48.0 - 2027-01-02

- `archive-cancelled` records a verified worker exit after HEAD changes without resuming work or resolving unknown effects.

- Implicit Reframe translates informal requirements into technical terms when useful for routing or planning. It preserves the original request, asks about material ambiguities and never selects an architecture by implication.

- Ask `chal:discover` or `chal:route` to reframe an idea in expert terms. Reframe works without pstack and stops at a rewritten request unless further discovery is requested.

- `chal:route` combines skills as needed. `chal:run` revises remaining steps as evidence changes without skipping gates. The optional standalone OMP footer shows mode, memory preference, bridge version and active Chaldea todo phase.

- Capture significant lessons in existing task reports. Ask `chal:ruminate` to identify recurring patterns across project tasks and `chal:meditate` to propose knowledge or skill improvements. Neither command edits skills or saves memories.

## 0.47.0 - 2026-12-30

- Ask `chal:discover` to "grill me" or stress-test a plan. Grill mode treats the plan as a decision tree and asks all currently independent questions in one numbered round, each with a recommended answer that "yes" accepts. It looks up facts itself and finishes when no open decision is left and you confirm. Product and Build modes still ask one question at a time, and no mode implements anything.
- Shorten skill text that repeated another rule. The size limits are unchanged.

## 0.46.0 - 2026-12-30

- Work in short branches: target four hours, limit 24. Promote reviewed nodes one at a time and clean up each worktree before starting the next.
- Check branch hygiene, path overlap, promotion eligibility and cleanup readiness with the read-only `chaldea-runtime trunk`. It never merges or deletes.
- Keep a review across a non-overlapping rebase for nodes that opt in with `carry_review`. `trunk check` returns Case B with exit 3, and every required check must pass again on the rebased head. All other nodes still need a new review when trunk moves.
- Match a commit to the uncommitted content that passed review. The engine records its Git tree in `status --json`, and `trunk check --pass-tree` blocks on any difference.

## 0.45.0 - 2026-12-29

- Open every brief and handoff with the requester's exact words and the approved reference. Label interpretations and added limits. The original words win over them within the assigned scope and authority, and never widen either. Cut secrets always, and private names and paths for public destinations.
- Check an approved design, specification, sample or contract item by item. An unexplained omission fails, and usable source is reused rather than redrawn. Implementation, verification and review each state these conditions, so managed turns receive them too.
- Review the brief against the original request before the code. A brief that changed the meaning is a finding.
- Send the first real render of user-visible work beside its reference early, without adding an approval step. A worker that cannot capture one says why and continues.

## 0.44.0 - 2026-12-22

- Register the approved global installation for automatic discovery during project setup. Compare verified shared versions with local skills without changing existing pins or redirecting registered workflows.
- Keep private files owned by the current Windows user even when an elevated installer defaults to the Administrators group.

## 0.43.0 - 2026-12-21

- Exercise Save and Reopen across two disposable Windows browser windows with local visual checks and continuous focus observation.
- Compare reviews with and without a verification brief on matched cases. Score detection, report corrections, completion and observed cost offline.

## 0.42.0 - 2026-12-21

- Use `chal:ratchet` to assemble review evidence and turn recurring defects into executable checks. UI verification can check focus continuity and visual results without taking over the active window.
- Track run-owned sessions and block completion until their exits are confirmed.

- List run-owned host reservations and release a single abandoned slot only after exit confirmation and reconciliation. Manager leases no longer depend on inherited descriptors closing.
- Read the next recovery step in `status` without taking over a live manager, resending uncertain calls or clearing holds.
- Preview resource limits alongside harness checks. Enforce host and project floors for free worktree disk space and available CPU threads at launch.
- Compare project completion, rework and priced outcomes with `insights`. Suggestions are for controlled evaluation, never automatic model changes.
- Check older global packages against their own skill inventory and reject unsafe project upgrades.

## 0.41.0 - 2026-12-21

- License original Chaldea work under the standard MIT License. Third-party terms remain unchanged.
- Install verified versions side by side. Use `chaldea doctor` to inspect a project, choose local or global skills with `chaldea init`, and pin or defer upgrades. Global updates leave project selections unchanged.
- Standalone workflows can start and resume beside unrelated files such as `engines/1.2.3`. Invalid registrations and redirects still block launch.

## 0.40.0 - 2026-12-21

- Set a fixed worker timeout or extend a progressing worker up to a hard cap. Resume preserved work only with explicit approval on the same revision and remaining budget.
- Pin verification criteria and require matching execution evidence before review. Detect empty test selections and carry safe repair locations across retries.
- Run an approved local verification profile with `chaldea-runtime verify`. Inspect project-local recurring failures without automatically changing rules. Score complete instruction-ablation pilots offline.
- Measure completion, rework and reported cost with coverage. Score defect detection against independently graded reference defects, not a verification token quota.
- Select suppression checks per project and approve justified exceptions for one exact source line in a trusted verification contract.
- Keep Lean 4 as the default. An explicit TLA+ request adds model checking without dropping Lean proofs.
- License original Chaldea work under MITNC-1.0 and include its notice in both archives and installed copies. Third-party terms remain unchanged.

## 0.39.0 - 2026-12-17

- Managed turns report bounded, content-free execution events and the write policy used by Claude Code, Codex, AGY and OMP. Empty write scopes now run read-only. Claude workers use task-scoped edit rules without shell access; unsupported rules stop launch instead of falling back to unrestricted edits.

## 0.38.0 - 2026-12-16

- Register one trusted workflow host per worktree with the portable installer. Ordinary OMP and standalone `chal:run` can now use the same pinned Rust engine, policy, limits and recovery key without a separate launcher or hook. Registration and inspection never dispatch tasks.

## 0.37.0 - 2026-12-16

- Exercise source-filtered detached workflow execution through worker, required checks, review and stopped reattachment, plus accelerated 24- and 48-hour recovery, waiting and expiry without model calls.
## 0.36.0 - 2026-12-16

- Choose ai-memory, Mnemosyne, both or neither per project or globally. Route authorized task recall through the coordinator; filter, deduplicate and flag disputed evidence for managed workers without giving the runtime provider access.
## 0.35.0 - 2026-12-16

- Select local research or causal investigation before changes and switch to a bounded optimization turn only on an approved final metric miss after passing regressions.
## 0.34.0 - 2026-12-16

- Replan eligible work around pending verification and repairs, and retain the failure category, episode and changed approach with each managed retry across manager restarts.
## 0.33.0 - 2026-12-16

- Select and deliver the appropriate embedded Chaldea procedure on each managed turn. Show the selection and reason in status without giving workers coordination or review authority.

## 0.32.0 - 2026-12-16

- Request supervised work through `chal:persistent` or `chal:route`. Install or upgrade the matching Rust manager with portable skills using `--runtime-dir` from a verified platform archive. No automatic startup or PATH changes.

## 0.31.0 - 2026-12-16

- Automatically start or rejoin the Rust supervisor from `chal:run` for authorized implementation work. Keep questions and standalone reviews interactive. Reuse the approved plan, limits and pending decisions after an interruption.
- Return a detached launch receipt and a private final report. Support resume-only startup under a user-configured process supervisor. Include the runtime in platform archives without installing an OS service.

## 0.30.0 - 2026-12-16

- Adapt the next worker strategy to classified verification failures and context gaps. Stop after three identical failures or five failed checks without verification, even when signatures alternate. Escalate ambiguous work rather than guessing.
- Require `decide --decision-id` for approval and rejection so a retry cannot answer a new request. Preserve selected fallbacks on upgrade and require independent recovery for missing worker reports after a scope violation.

## 0.29.0 - 2026-12-16

- Add an opt-in OMP print-mode adapter with capability checks, separate role sessions, restricted tools and JSON usage receipts.

## 0.28.0 - 2026-12-16

- Wait without model turns for trusted build, test and CI notifications, rate-limit resets, resource capacity and human decisions. Resume independent tasks first and preserve waits across restarts.

## 0.27.0 - 2026-12-16

- Run the optional supervisor with `start --watch` or `resume --watch`, a durable deadline and measured resource budgets. Preserve single-shot operation and refuse concurrent local managers.

## 0.26.0 - 2026-12-16

- Ignore legacy caller metadata when reading review evidence, including numeric launch revisions. Preserve the final finding block across supported verdict line endings.

- Show observed per-attempt usage, timing, outcomes and intervention time separately from supervisor liveness. Carry structured, scoped review locations into same-candidate amendments without forwarding transcripts.

## 0.25.0 - 2026-12-14

- Distinguish examples from requirements, consider reuse or no change, and plan a representative case before scaling. Check simplification across callers, verify first use in isolation, and calibrate changed review scoring rules before ranking.
- Separate twelve frozen evaluation tasks from judge rubrics and define the opt-in instruction pilot before merge automation.
- Score matched A/B/C observations offline with `chaldea-experiments --mode score-ablation`. Report safety, false completions, paired measurements and spend per success without running models or changing the four-arm resume protocol.

## 0.24.0 - 2026-12-14

- Preserve findings, ruled-out causes and failed attempts when work risks being lost. Keep worker notes out of independent reviews. Managed retries and fallback workers get scoped attempt and check history without replaying transcripts.
- Compare four handoff strategies with `chal:review-eval` and score existing paired observations offline with `chaldea-experiments --mode score-resume`.

## 0.23.0 - 2026-12-13

- Document shared project settings and recovery across Claude Code, Codex and OMP. Cover session isolation, damaged settings, competing saves and installer repair without enabling integrations or changing defaults.

## 0.22.0 - 2026-12-13

- Enforce shared host and project resource limits for opted-in unattended turns and DoD commands. Unconfirmed exits retain their reservations until reconciled.
- Report verification holds and retry denied verification without charging another worker. Check for mutations before releasing each command's reservation.

## 0.21.0 - 2026-12-13

- Bind optional trusted preferences to an unattended run. Preserve role and budget across preference changes, reject stale review candidates and suppress competing interactive guidance in managed children.

## 0.20.0 - 2026-12-13

- Add optional Antigravity CLI guidance for a single trusted workspace, including changed-only invocation hooks, child isolation and recovery after a confirmed standalone `/compact`. No IDE or unattended support is implied.

## 0.19.0 - 2026-12-13

- Add optional standalone Codex hooks for changed guidance, resume, fork, compaction recovery and isolated subagents. Review all four hooks in a private profile before use. No automatic registration, trust, settings changes or dispatch.

## 0.18.1 - 2026-12-13

- Release Unix settings locks when the operation finishes, even if a concurrently launched process still holds an inherited descriptor. An active reader or writer continues to exclude other writers.

## 0.18.0 - 2026-12-12

- Add optional standalone Claude Code command hooks for session start, resume, compaction, submitted turns and isolated children. Repeated events do not repeat unchanged guidance. Submitted text never saves a preference or confers authority. No automatic hook registration.

## 0.17.0 - 2026-12-12

- Add an opt-in standalone OMP/Pi extension. Inspect preferences, confirm branch-local mode changes and compose guidance with other extensions. Durable edits remain previews. No hooks, providers, user files or harness permissions are installed or changed automatically.

## 0.16.0 - 2026-12-12

- Restore explicit preferences and replay protection only for the exact conversation branch. Fork from a selected checkpoint, isolate dispatched children and refresh guidance after genuine context loss. Hosts can keep validated native records or use private storage outside the checkout. No assignment or permission is recovered from a checkpoint.

## 0.15.0 - 2026-12-12

- Add host-neutral `chal:settings`, `chal:mode` and `chal:status` operations. Preview resets and durable changes before confirmation, reject duplicate control events and distinguish configured settings from delivery and enforcement evidence. No hooks or native commands are installed.

## 0.14.0 - 2026-12-12

- Add an optional Rust settings library for scoped preferences, provenance, stricter limits and confirmed single-key saves. Reset removes only the selected override, not mandatory gates, other scopes' requirements, dispatch policy or run state. Portable installation does not enable hooks or create settings files.

## 0.13.0 - 2026-12-12

- Replace the Python package verifier, installer, unattended runtime, tests and experiments with Rust workspace crates. `bash install.sh` uses a prebuilt installer or a local release build; it no longer invokes Python. See [installation](docs/install.md#new-installation-or-explicitly-requested-package-upgrade) for prerequisites.
- Keep the runtime optional and its existing SQLite state format. Use `chaldea-runtime` instead of `python3 -m chaldea_runtime`. The [runtime guide](docs/unattended.md) covers switching and offline verification.
- Portable upgrades accept `--legacy-python-root` for a retired v0.12.0 package. Check, back up and remove only exact legacy scripts; refuse modified files and preserve user code and state.
- Fence unattended process launch and prompt delivery against cancellation and manager takeover. Recover unstarted worktree reservations without treating a missing PID as proof of exit.
- Audit startup writes when prompt delivery fails before the first byte. Hold partial deliveries for reconciliation even if the child prints a verdict. Pin the retired package directory through cleanup and rollback to prevent a path swap from redirecting the upgrade.

## 0.12.0 - 2026-12-12

- [D032](docs/DECISIONS.md#d032--optional-single-host-unattended-run-manager-issue-9): add an **optional**, opt-in single-host unattended orchestration runtime ([`docs/unattended.md`](docs/unattended.md), `runtime/chaldea_runtime/`, unbundled from `install.sh` like `formal/`) alongside a Lean 4 runtime safety model ([`formal/ChaldeaFormal/Runtime.lean`](formal/ChaldeaFormal/Runtime.lean), [`RuntimeTrace.lean`](formal/ChaldeaFormal/RuntimeTrace.lean)) for [Issue #9](https://github.com/tipsy-kereru/chaldea/issues/9):
  - **Formal safety model (`formal/`)**: proves monotonic coordinator lease epochs, stale-epoch fencing, single-writer exclusion, receive-record-before-ACK atomicity, idempotent delivery, unknown-outcome outbox hold (`reconcileHold`, blocking rescheduling), reviewer/out-of-scope write denial, consolidated per-task decisions with independent task progress, terminal `rejected` status preventing unverified run completion, budget/cancellation stops, Orca-close decoupling, and three-party task completion (0 `sorry`, 13 runtime trace fixtures in `formal/fixtures/runtime/`, 10/10 single-rule mutants killed, `--runtime` / `--runtime-single` modes in `chaldea-trace`). Existing `Run.lean`, `workflow.md` `stateDiagram-v2`, and its 20 coordinator fixtures are unchanged.
  - **Optional run manager (`runtime/chaldea_runtime/`)**: Python 3.9+ stdlib + SQLite WAL stored strictly outside the repository/worktree (rejecting symlinks, NTFS junctions, and linked-worktree git common dirs), transactional receive+outbox commit before ACK, single-target PID exit checks and cleanup (`process_fence.py`, D030), 5-second two-observation disk gate + hardened D025 `allowed_paths` / unauthorized-commit check + post-DoD mutation guard + F3 failure signatures (`disk_gate.py`), DAG-aware scheduling (`scheduler.py`), consolidated single-decision blocking (`decisions.py`), and `chaldea-trace --runtime-single` trace export (`trace_export.py`).
  - **Headless harness adapters & read-only Orca observer (`adapters/`, `orca_bridge.py`, `cli.py`)**: read-only baseline `AGENTS.md` `chaldea-harness` policy parser (refusing dirty worktree policy files), pre-assignment capability preflight, non-interactive `claude`, `codex`, and optional `agy` (Antigravity CLI via `--input-format stream-json` / `--output-format stream-json` stdin NDJSON and session-only `--settings` deny rules + `agy login --status`) adapters with anchored final-line verdict parsing and D031-compliant read-only Orca observation decoupled from cancellation.
  - **Rules, CI, and deferral**: [`chal:run`](skills/run/SKILL.md) (`20,515` B) and [`chal:recovery`](skills/recovery/SKILL.md) (`6,130` B) document opt-in unattended execution within D021 byte budgets (`skills/harness` untouched at `8,189` B; all 22 skills `174,910` / `180,224` B); `.github/workflows/verify.yml` runs `--runtime` fixtures, `runtime/tests`, and `run_experiments.py` Lean replay; rewriting existing Python scripts (`install.sh`, `scripts/verify.py`, `scripts/test_install.py`) in Rust is deferred as a future todo in D032 and [`docs/ROADMAP.md`](docs/ROADMAP.md).

## 0.11.5 - 2026-12-11

- [D031](docs/DECISIONS.md#d031--orca-ade-default-session-tabs-and-new-coordinator-tab-switch-guidance): make Orca ADE visible session tabs the default launch surface when Orca CLI is installed and ready (`orca status --json` read-only confirming `app.running` and `runtime.reachable`/`state`, with `caller.orcaSessionId` optional; never auto-running `orca open`; resolving the host's Orca binary per `orca-cli` with `orca-dev` gated on `ORCA_DEV_REPO_ROOT` and no silent fallthrough). [`chal:harness`](skills/harness/SKILL.md#13-discover-harnesses-logins-usage-and-rankings) checks Orca CLI readiness in Step 1, prefers `orca agent installed --json` launch IDs when Orca is active, and keeps session launching out of `harness`. [`chal:run`](skills/run/SKILL.md#orca-dispatch-and-agent-execution) creates worker, reviewer and coordinator sessions as visible Orca tabs without stealing focus (`--focus` only on request) and, when a new coordinator session opens on a terminal surface in ready Orca, prints a shell-quoted manual `<resolved-orca> terminal switch --environment <local-or-env> --terminal <handle>` command built solely from trusted host resolution and the launch receipt (or the receipt's Orca session ID for chat launches) without running `terminal switch` automatically. Tightened prose keeps `harness` at `8,189` B, `run` at `20,785` B, and all 22 skills at `175,032` / `180,224` B; no ceiling, installer, stateDiagram or Lean model changes.

## 0.11.4 - 2026-12-11

- [D030](docs/DECISIONS.md#d030--run-end-coordinator-process-level-and-confirmed-stale-session-cleanup): extend [D023](docs/DECISIONS.md#d023--retire-worker-sessions-that-are-no-longer-needed) session retirement in [`chal:run`](skills/run/SKILL.md#orca-dispatch-and-agent-execution) and [`chal:recovery`](skills/recovery/SKILL.md#session-recovery-and-return) with four lifecycle safeguards: (1) a final session/process cleanup pass at `Complete/next` and terminal `Escalate` (retiring unneeded sessions while allowing clearance/resume sessions on resumable blockers); (2) trusted-record ownership checks and surface-matched single-target shutdown plus actual exit verification across `worker-start` supervised Orca dispatches (`worker-release`/`worker-stop` without double-running `terminal close` on `closed_agent_terminal`/`release_pending`/`release_unknown`), context-only/direct Orca terminals (`terminal close`, `--tab` only after `--include-visual-layouts` confirms sole pane ownership), and non-Orca/background processes (`claude stop` without `claude rm`, `omp ps stop`/`kill`, exact run-owned PIDs), treating `stop_unknown`/`release_unknown`/`release_pending`/`unverifiable`/`retained`-without-close/live PIDs as unconfirmed; (3) dedicated coordinator retirement by a parent orchestrator or clean auto-exit only after child cleanup, `context_end`/handoff save and final report delivery when trusted launch/parent metadata marks it run-only (never closing interactive user shells); and (4) read-only cross-run candidate listing (`run-list` + `worker-list --run`, excluding interactive `claude` sessions and treating `exited` rows as report-only, worktree-scoped `omp ps`), **explicit per-ID user confirmation**, and pre-close identity/state re-verification before cleaning stale prior-run sessions (routed via [`chal:route`](skills/route/SKILL.md)). Pure leaf restatements in `run` were trimmed per D021 (`174,999` / `180,224` bytes total); no new skill, script, stateDiagram change, Lean model change or ceiling change.

## 0.11.3 - 2026-12-11

- [D029](docs/DECISIONS.md#d029--usage-checks-and-artificial-analysis-rankings-in-harness-selection): [`chal:harness`](skills/harness/SKILL.md#13-discover-harnesses-logins-usage-and-rankings) now follows a five-step flow when defining or updating a harness policy: discover installed harnesses (`omp`, `codex`, `claude`, `agy` first, plus others/Orca), verify real logins and read-only CLI usage limits (`omp usage --redact --no-extensions --json`, `agy usage --json` across every quota group such as Gemini and Claude/GPT alongside all `agy models` families, or any non-interactive CLI usage command listed in `--help`; marking CLIs without one `unobserved via CLI`, showing `omp usage` separately as OMP-account reference, and allowing optional `/usage` or `/status` paste), read `https://artificialanalysis.ai/leaderboards/models` read-only with zero project/account data sent (falling back to local catalogs if unavailable), recommend and ask for coordinator, worker tiers and model-vendor-independent reviewer across observed harnesses and model families (e.g. Gemini vs Claude in `agy`) from per-group usage and matched rankings, then check usage limits to recommend and ask for different-provider or separate-quota-group fallback rows (keeping `approval` last and explicit final-table confirmation). Read-only policy lookups remain purely local. Tightened `harness` prose to 8,176 bytes under the 8,192-byte leaf ceiling; no schema, installer, workflow or ceiling changes.

## 0.11.2 - 2026-12-10

- [D028](docs/DECISIONS.md#d028--approval-mode-for-launched-sessions): the [`chal:harness`](skills/harness/SKILL.md#the-recorded-policy) policy accepts an optional `approval: auto` or `ask` row, asked as the last question with `auto` (yolo) as the default and the recommended setting. With `auto`, [`run`](skills/run/SKILL.md#orca-dispatch-and-agent-execution) launches every session it creates from the policy with that harness's auto-approve option, read from its installed help and passed as a launch flag only. `ask` or no row keeps the harness's own default. Scope, allowed paths, DoD, the reviewer's read-only role and every authority limit are unchanged. The Korean request example and one duplicated commit-authority sentence were cut from `harness` to stay under its byte ceiling.

## 0.11.1 - 2026-12-10

- [D027](docs/DECISIONS.md#d027--usage-limit-fallback-sessions): the [`chal:harness`](skills/harness/SKILL.md#the-recorded-policy) policy accepts optional `worker fallback` and `reviewer fallback` rows. When a worker or reviewer session stops on its harness's usage or rate limit, [`run`](skills/run/SKILL.md#mailbox-resumption-and-failure-recovery) tells the user, writes a continuation brief from the original brief, the worktree's disk state and the stopped session's output, launches a session from the fallback row in the same worktree under the same task, run and round, and retires the stopped session. Without a fallback row it reports BLOCKED and asks. No new skill, script, state or authority.

## 0.11.0 - 2026-12-09

- [D026](docs/DECISIONS.md#d026--bounded-measured-optimization-skill): new skill [`chal:optimize`](skills/optimize/SKILL.md) (22 skills) for several measured attempts at one approved metric. It fixes the metric, the maximum attempts and the procedure before the first run, repeats the baseline, changes one thing per attempt, keeps a change only when its worst run beats the current best's best run and the regression checks pass, undoes exactly that attempt otherwise, and hands the result to verification and independent review. When the separately installed [paper-moon](https://github.com/tipsy-kereru/paper-moon) skill is available and existing authority covers its branch, worktree and commits, its loop runs the attempts under these limits; otherwise a small built-in loop handles command metrics. The skill recommends paper-moon when a task needs more, and never installs it unasked. `route` and `implement` point to it.
- [D025](docs/DECISIONS.md#d025--changed-paths-checked-against-allowed-paths-at-the-disk-gate): the [`run`](skills/run/SKILL.md#disk-gate-and-same-revision) disk gate now compares every path changed or created since the node's recorded base/dirty identity with the node's allowed paths before a reviewer is assigned. One outside them returns to development or to a scope decision. No new skill, script, state or authority.

## 0.10.1 - 2026-12-09

- The owner adopted the Lean model's reading of D022 findings F1–F6. The [workflow stateDiagram](docs/workflow.md#state-and-ownership) now has one `Delivery` phase (commit and PR, or a local snapshot), escalation from the machine gates after three consecutive failures with the same signature, a return to revalidation when content changes after delivery, escalation when content changes after a round-three PASS, the merge step with separately granted authority, and a new milestone at round zero for the user's new scope decision after escalation. `run` states the same escalation rules. The model's recorded diagram hash is updated; no proof changed.
- D022 now records that a requested TLA+ model replaces the Lean one unless the user also asks for Lean.

## 0.10.0 - 2026-12-09

- [D024](docs/DECISIONS.md#d024--harness-and-model-policy-skill): new skill [`chal:harness`](skills/harness/SKILL.md) (21 skills). It discovers installed harnesses and model IDs read-only, shows the recorded policy, and asks or recommends, then saves on explicit confirmation, a policy for the coordinator, three worker tiers and the reviewer in a `chaldea-harness` block of the project `AGENTS.md`. `init` and an approved `update` offer it once (answer, recommended setting, or skip); `run` launches workers and reviewers from it; `route` and the managed block route to it.
- [D023](docs/DECISIONS.md#d023--retire-worker-sessions-that-are-no-longer-needed): the coordinator closes a worker or reviewer session once it is certainly no longer needed, mid-run or after its response is reconciled. It closes only the exact handle its run created, never in bulk, keeps a session that may still get a repair or re-review, and records closures and sessions left open in `context_end`.
- [D022](docs/DECISIONS.md#d022--lean-as-the-default-formal-methods-tool) approved: Lean is the default formal-methods tool. [`plan`](skills/plan/SKILL.md) requires a Lean model with proofs before implementing a node whose correctness rests on safety invariants of a state machine, protocol, authority rule or concurrency/ordering rule, and records why Lean does not apply otherwise; a TLA+ model the user asks for replaces the Lean one, unless the user also asks for Lean, without a follow-up question. [`init`](skills/init/SKILL.md) inspects elan and installs or upgrades it to the latest release, and an approved [`update`](skills/update/SKILL.md) upgrade also upgrades it, under the [Lean toolchain procedure](docs/install.md#6-lean-toolchain) (digest-checked, user home only, no per-task approval). `install.sh` prints a `NOTICE` when `elan` is missing and never installs it. The managed block names the Lean exception to its install rule. `route` uses TLA+ `statechart` only on request. D018 is amended.
- CI job `formal` installs the latest elan (SHA-256 checked), builds the proofs, fails on `sorry` and replays the trace fixtures.
- [`formal/`](formal/README.md) adds a Lean 4 model of the `chal:run` coordinator with machine-checked safety invariants (completion only on same-revision three-party evidence, merge only with user-granted authority on that revision, reviewer-only verdicts, three-round cap, no round reset within a milestone, fresh observations after a non-PASS verdict) and a `chaldea-trace` checker with 20 fixtures that reports rejected coordinator actions and contradicted phase claims. Six formalization findings (F1–F6) await an owner decision. Lean is not an installation or runtime requirement of Chaldea.
- `scripts/verify.py` fails when the workflow stateDiagram changes without the model's recorded hash; `scripts/test_install.py` adds 5 `FormalModelSyncContract` tests (4 defect fixtures and the diagram-only scope).

## 0.9.2 - 2026-12-06 (source, not tagged)

- Prose diet: the always-loaded managed block in `AGENTS.md` and the block `install.sh` writes are now short routing bullets plus the hard boundaries, pointing to `respond`, `verify`, `context`, `run` and the install guide for detail (root block 7,787 → 3,024 UTF-8 bytes; installer snippet 8,167 → 2,888 bytes for the representative skill root). Existing installs pick up the shorter block on the next approved upgrade.
- `scripts/verify.py` enforces prose budgets: managed block ≤ 4,500 UTF-8 bytes (root and installer), skill descriptions ≤ 256 characters (`investigate` ≤ 100 per D020, `plan` ≤ 360), `SKILL.md` ≤ 28,672 bytes for entry skills and ≤ 8,192 for leaves, all skills ≤ 163,840. `scripts/test_install.py` adds defect fixtures proving each check fails, plus fresh-install and oversized-0.9.1-block upgrade checks.
- `chal:review-eval` adds opt-in [blind ablation and prose pruning](skills/review-eval/SKILL.md#blind-ablation-and-prose-pruning): byte inventory, three-way triage, pre-registered keep rule, A/B/C isolated runs, transcript audit, blind judging, and protection for safety invariants. ROADMAP Stage 4 aligns.
- Project template, agent guide and workflow add periodic backward prose audits to complement the correction ladder. See [D021](docs/DECISIONS.md#d021--prose-diet-meta-lints-and-blind-ablation-pruning).

## 0.9.1 - 2026-12-01 (source, not tagged)

- `chal:investigate` may consult an already available `leanrea-static` skill, read-only, for questions about a provided local distributed artifact: file format, embedded versions, dependencies, provided license metadata or differences between builds. Source questions still use source/search/LSP. Without the skill, existing local read-only metadata tools or an `unknown` answer apply; inspection stays local and offline, with no installation, execution, modification or extraction of the artifact and nothing about it sent to an external service. Source and artifact evidence are cited separately, and missing metadata is never inferred from a filename or dependency declaration.
- `chal:investigate` loads its context prerequisite together with the skill, before any source, artifact or helper-skill read. Its `description` is now that instruction plus "Read-only code research", within 100 characters: a harness can act before the skill body loads, and omp replaces longer descriptions with a model-written summary that dropped the order. See [D020](docs/DECISIONS.md#d020--optional-leanrea-static-artifact-metadata-in-investigate).

## 0.9.0 - 2026-12-01 (source, not tagged)

- Optional [Deft MCP](https://usedeft.dev/docs/mcp) skill research in `chal:plan`, used only when you ask for external skills and after local evidence, with generic queries; results are cited and validated in the project, never installed or executed. When Deft is absent, plan gives the setup commands for your harness once and continues; when it is disconnected or denied, plan suggests a reload or interactive approval. See [D019](docs/DECISIONS.md#d019--optional-deft-skill-research-in-plan).
- `chal:init` adds one setup hint to its report when the session lacks Deft and holds the shared [setup reference](skills/init/SKILL.md#deft-setup-reference) for Claude Code, Codex, agy and OMP, including profile caveats and a `list_topics` smoke test. Nothing is registered automatically.

## 0.8.1 - 2026-11-29 (source, not tagged)

- [Verification](skills/verify/SKILL.md#verdict-and-return) distinguishes missing evidence from an observed failure for each acceptance condition. [Review triage](skills/review-triage/SKILL.md#validating-a-correction) compares proposed corrections with the current rule on independent cases before adoption.

## 0.8.0 - 2026-11-27 (source, not tagged)

- Correction ladder: `chal:review-triage` records a promotion (architecture/API, type, lint/static check, test, prose rule, or `none` with a reason) for blocking and repeated findings; `chal:run` closes with a Promotions record. The workflow, PR template and project AGENTS template align; `chal:implement` rejects a justifying comment in place of a root-cause fix. See [D018](docs/DECISIONS.md#d018--correction-ladder-and-mechanical-checks).
- New [agent guide](docs/agent-guide.md) and an agent index in the README, checked by `scripts/verify.py`.
- `.gitattributes` keeps LF on checkout, so Windows `core.autocrlf=true` no longer breaks `install.sh` or `scripts/verify.py`.

## 0.7.0 - 2026-11-27 (source, not tagged)

- `chal:init` detects pstack in the selected harness, offers a scoped installation, remembers declines and reports the installed version. Updates follow the optional Ponytail cadence and require pstack-specific approval. See the [installation choices](docs/install.md#pstack-companion-check).
- `chal:route` and run leaves may use installed `poteto-mode` as a [helper index](skills/route/SKILL.md#optional-pstack-helper-lookup). Chaldea retains the only coordinator, authority gates, review rounds and DoD. No new packaged skill, installer action or pstack dependency.

## 0.6.2 - 2026-11-26 (source, not tagged)

### Optional companion

- Document how to check Ponytail across omp, Codex and Claude Code during version checks, at most weekly. Installation and upgrades require separate Ponytail approval; Codex hook trust remains a human step. See the [companion procedure](docs/install.md#ponytail-companion-check).

## 0.6.1 - 2026-11-11 (source, not yet published)

### Installer

- Accept 0.3.0 managed blocks whose `패키지 버전:` or `패키지 소스 버전:` declaration line continues with prose after `X.Y.Z.` (for example `패키지 버전: 0.3.0. Caldea ...`). Those projects previously failed preflight with "Ambiguous or malformed managed version declaration" and could not upgrade directly.
- The relaxation applies only to those two legacy labels. Current `Chaldea version:` declarations, a bare trailing period, non-space suffixes, and multiple declarations are still refused before any write.

## 0.6.0 - 2026-11-11 (source, not yet published)

### Discovery interview

- Add `chal:discover`, an early-stage interview skill. It researches the project first, asks one question at a time, pushes vague answers toward specific evidence, takes a position on each answer, confirms numbered premises, compares a minimal and a target approach, and records an approved discovery brief for `chal:plan`.
- Combine product questions (demand, status quo, first user, narrowest version, observation, durability), selected by product stage, with technical questions (outcome and non-goals, constraints, reuse, DoD, authority, risk and revert). Build mode replaces product diagnosis with generative exploration for prototypes, learning, and infrastructure.
- Keep the hard gate: discover never implements, scaffolds, commits, installs, or sends; it creates no run or round, and an approved brief is planning input, not authority. The brief is saved only with write approval.
- Route unclear-goal and "interview me" requests to discover, let the `chal:run` scope phase and `chal:plan` consume its brief, and expand the package, installer, and verifier inventory to twenty skills. `discover` has no `caldea-` legacy input because it never shipped under that name.
- Adapt ideas from gstack `office-hours` at revision `f0cd9f8c4b453c1eadd714e4149174ee01179eae` (MIT) in original wording, without upstream text, scripts, telemetry, or state stores.

## 0.5.0 - 2026-11-05 (source, not yet published)

### Product and invocation

- Introduce Chaldea as **Continuous Hands-off Agentic Loop for Development, Evaluation & Assurance**: an evidence-driven skill package that continues approved work inside an existing agent harness.
- Expose the nineteen skills through the `chal` plugin namespace (`/chal:<skill>`) and `chal-<skill>` portable installations, while preserving single-coordinator ownership, independent review, the three-round cap, and same-revision completion evidence.
- Use `https://github.com/tipsy-kereru/chaldea` as the repository location. A source version or pinned documentation link does not establish release-tag publication.

### Initialization and upgrades

- Compare project declarations and installed metadata before installation or migration; preserve read-only comparison, newer-version protection, selected installation scope, and native/portable boundaries.
- Preserve project-local state originals in non-clobbering backups when migrating supported names. Use atomic no-replace state moves and recovery, refuse unsafe path redirects, and keep opaque state bytes and unrelated user files intact.
- Extend managed-skill and routing migration with explicit ownership, backup, rollback, and old/new installer-lock coordination.

### Memory guidance

- Make ai-memory the default task/session memory and Mnemosyne an optional graph; navigate current code with source/search/LSP without a second mandatory memory store.
- Add initialization checks and approved, version-matched installation instructions separating binary, server, scope, MCP recall, lifecycle capture, and session closure.
- Define recall/storage points for session start/resume, planning, ongoing work, task reports, explicit durable notes, and actual next-session handoff; preserve scoped access, read-only roles, sensitive-data boundaries, and no duplicate handoff/finalization.

### Documentation and language

- Expand the README's product context, autonomy boundaries, coordinated-loop diagram, invocation examples, and upgrade guidance.
- Write authored documentation and skill instructions in English while supporting English and Korean requests and responses through the same workflow.
- Preserve checksum-protected source references, legal attribution, and factual historical execution evidence. No runtime daemon, lifecycle-hook registration, or home-installation update is introduced.

## 0.4.0 - 2026-11-04

Release tag: `v0.4.0`. Publishing this package does not upgrade home/other-project installations or change external settings.

### Features

- Split the workflow into 19 callable `caldea:<skill>` procedures. `caldea:run` retains the single coordinator, existing milestone loop, same-revision PASS and three-round review limit. `caldea:route <query>` executes the selected skill for users or agents without creating a nested run, resetting rounds or elevating permissions.
- Add `caldea:init` for project setup and upgrades: compare the AGENTS Caldea version with the selected package, treat missing version declarations as legacy, and perform needed installation/upgrades through `update` in the same task. Stamp the selected VERSION (currently 0.4.0), preserve project rules, skip matching reinstallations, and do not downgrade newer declarations/metadata. Check required tools and install missing tools within the approved scope.
- Add read-only review, conditional security review, evidence-based finding triage, CI gate, content-based human approval/risk, recovery and review evaluation skills. Carry Testing / Risk / How to revert through existing reports.
- Add Claude Code and Cursor plugin manifests named `caldea` for native namespacing; adapt the same sources to portable `caldea-*` skills without claiming universal slash-command support.

### Installation and verification

- Install and check the catalog-defined inventory with version/ownership/path preflight. Back up and retire only known managed legacy files, preserve unmanaged skills and user siblings, and update the overlapping `caldea-update` path in place.
- Add repository-only GitHub Actions source using the existing package/install checks, hosted runners, read-only permissions and full history. Required checks, branch protection, provider services and actual merge blocking remain separately approved/verified.
- Preserve the response skill's upstream MIT license and seeded reference bytes. Record pstack's pinned routing/verification ideas without importing its model settings, autonomy grants, plugins or hooks.
- Serialize installers across projects sharing a skill root, rebuild snapshots under locks, and continue independent rollback entries after concurrent-path failures while retaining the original error. Keep native-only completion independent of portable installer checks.

### Documentation

- Refresh both READMEs, installation/workflow guides, the project template and Claude entry point with init-first setup/upgrade examples, comparison-only requests, version branches and the canonical AGENTS declaration. Keep native-only and portable requirements distinct; preserve historical release/research records.

### Browser guidance carried forward

- Prefer installed, connected Aside and Lightpanda for browser work, subject to explicit user/harness/project browser requirements. Route user interaction, confirmation, visual checks and tasks that ordinary headless browsers cannot complete to Aside; prefer Lightpanda for lightweight non-visual headless automation, with evidence-based fallback to Aside, including its headless mode when appropriate.
- Distribute the guidance through the standalone milestone skill, managed AGENTS snippet, repository entry point, project template and workflow documentation. Preserve required verification and approval boundaries; do not automatically install browsers/MCP servers or transfer private sessions between tools.

## 0.3.0 - 2026-10-13

### Features

- Add `caldea-update` for explicit installation upgrades or read-only version checks. Resolve stable remote tags using numeric SemVer, pin the selected checkout, preserve the actual project/harness/skill root and follow the destination version's installation contract.
- Bundle and verify all three managed skills through the existing installer. Require post-install checks and actual loaded-version evidence, including self-updating the update skill; preserve unmanaged collisions, project authority and external integrations.

### Documentation

- Route installation update requests through the new skill and document latest-stable and exact-tag usage. Source development/release requests do not authorize home installation updates, automatic updates or downgrades.

## 0.2.0 - 2026-10-13

### Features

- Bundle a Korean-adapted `i-have-adhd` response skill from ayghri/i-have-adhd, pinned to revision `1ecea1993b7fce257ffbd686c070948b5e07eda6`, with its MIT license. Lead with actionable answers, number steps, make results visible and group long lists without hiding required evidence.
- Install and read-only check both managed skills and the response skill license. Preserve unmanaged skill collisions, project rules, backups, idempotency and preflight validation; no upstream plugin, hook or runtime download.

### Documentation

- Apply accessible response defaults through the installed AGENTS marker, milestone loop, project template and installation guidance, including non-milestone replies, user language/format overrides, full explanations and normal-mode opt-out.
- Preserve permissions, DoD, same-revision review and machine-readable reports. Require separate verification of both loaded skill versions rather than treating copied files as native harness activation.

## 0.1.2 - 2026-10-09

### Improvements

- Add task-level `context_start` and `context_end` to the existing brief/report. Verify relevant current evidence before new work, handoff or resume; reconcile the completion report before dependent work.
- Reuse valid context within a task and refresh only affected inputs after external changes. Record failed/blocked outcomes too; preserve read-only review, revision gates, memory scope and session lifecycle boundaries.
- Distribute the checkpoints through the self-contained skill, managed AGENTS routing, project template and workflow guide. No new hooks, memory backend, router or per-tool recall loop.

## 0.1.1 - 2026-10-08

### Fixes

- Correct pinned installation instructions for the private repository: use existing SSH access, document authenticated HTTPS as an alternative, and read the local checkout when an unauthenticated web reader cannot fetch the guide.
- Preserve published v0.1.0; do not rewrite its tag or change repository visibility or global authentication settings.

## 0.1.0 - 2026-10-08

First versioned release; earlier M1 work was untagged.

### Features

- Reinforce the existing milestone loop with validation-bar protection, conditional security threat checks and measured performance verification. Preserve roles, authority, DoD, same-head PASS and the three-round limit.
- Add a canonical VERSION, skill `metadata.version`, installer `--version` and version-pinned installation guidance in the managed project marker. Reject mixed package/skill versions before writes.

### Documentation

- Add AGENTS.md and CLAUDE.md discovery entry points for agent harnesses, with pinned-tag installation, upgrade, read-only checks and loaded-version verification.
- Document installation boundaries and the actual verification evidence. No external agent-skills plugin, router or hook is installed.
