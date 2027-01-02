# Single-host workflow runtime

## Automatic workflow handoff

For an authorized implementation or fix, `chal:run` turns the approved plan into a private JSON file and invokes the supervisor **before** dispatch. Users do not have to compose a second task specification or run `start` and `resume`. This is a coordinator action, not a prompt hook. Questions, research, review-only work and managed children never start a workflow. The installer never starts a manager.

In ordinary OMP and standalone sessions with a [registered host](install.md#registering-a-workflow-host), first verify the approved executable independently. Use the same worktree root and absolute executable for both calls:

```bash
"$bin/chaldea-runtime" handoff --worktree /work/example
# After validating the brief and saving HOST/plans/issue-42.json:
"$bin/chaldea-runtime" handoff --worktree /work/example --key issue-42
```

The first call returns the binding and ceilings without dispatch. Linked worktrees require read-only Git common-root resolution before saving any plan. The second call uses `HOST/AGENTS.md`, `HOST/state` and the registered settings roots; it cannot override them. Supply explicit retry, turn, cost and deadline limits within the ceilings. For interrupted work reuse the same key, registration and bytes **with `--resume-only`**; a missing run must not seed another. The installed engine refuses direct `workflow` for a registered worktree, including a damaged receipt. Reconcile unfinished runs before changing the registration; do not switch binaries to bypass it.

Use a trusted matching executable, a private plan and state directory outside worker-writable trees, a clean committed or trusted external [harness policy](../skills/harness/SKILL.md) with `approval: auto`, and separately authorized providers, commands, unattended operation and limits. The caller controls those paths and the environment. Neither the policy flag nor JSON text grants authority. Commands run with the manager's privileges; do not accept a plan from a checkout, model output or a worker without validating it against the approved brief. If permissions, tools or required checks cannot be represented, stay interactive when permitted or report the blocker. Do not run a second dispatcher.

Start from a clean approved Git worktree; use interactive handling for pre-existing edits. A matching recovery may contain the worker's edits. Submit only nodes allowed to proceed without another external gate. Substitute the actual full HEAD, approved key, limits and argv below. The compiled task IDs are one-based, in order. `depends_on` can reference only earlier tasks. `budget_active` (duration) and `budget_tokens` are optional. Only unregistered `workflow` may omit `budget_retries`. Keep the original bytes, including whitespace, for recovery.

```json
{
  "kind": "execute",
  "key": "issue-42",
  "head": "0123456789abcdef0123456789abcdef01234567",
  "worker_tier": "standard",
  "budget_turns": 6,
  "budget_retries": 2,
  "budget_usd": 5,
  "deadline": "2h",
  "tasks": [{
    "title": "Fix addition",
    "spec": "Make the signed addition test pass without changing its assertions.",
    "allowed_paths": ["src/calc.rs"],
    "dod_commands": [["cargo", "test", "--locked", "signed_addition"]],
    "depends_on": []
  }]
}
```

Only for a separately authorized **unregistered** setup, supply all paths explicitly:

```bash
chaldea-runtime --state-dir /private/state workflow --worktree /project --agents-md /project/AGENTS.md --plan /private/issue-42.json
chaldea-runtime --state-dir /private/state status --run-id <run_id> --no-orca-probe --json
```

The default launcher starts the same executable in a separate session or detached process group with no terminal input. It returns a JSON receipt, not a verdict. `started` and `resumed` indicate a manager lease; `attached` observes the existing owner; `stopped` does not restart terminal work or renew an expired limit. Repeating the same invocation uses the same worktree and key. A changed plan, effective role policy, authentication check flag or settings roots cannot replace the original binding. Use the same private state directory and any approved `--settings-global` and `--settings-host` on every call. Reconcile or cancel an unfinished assignment before requesting a different one. Do not use manual `resume` for a workflow.

Follow `status`, `decisions` and the receipt's `report` path. The manager writes its final notes and snapshot there on orderly exit; a hold, limit, missing report or launch receipt is not success. Repeat the same request after an interruption. Recovery requires the original Git common root and, until the first worker, the original clean baseline. A cancelled or expired run can still reconcile outstanding processes under the manager lock, without dispatching another turn. Unconfirmed exits remain held. Require verified task results, independent PASS and any additional project gates before claiming completion. A host that kills its whole process tree can still interrupt detached work.

Keep the checkout and its parents stable while the manager is running. Approval follows neither a different HEAD nor another Git common root, even when the files look identical. The manager rechecks identity when dispatching, running DoD and accepting evidence. These checks do not isolate a hostile process with the same filesystem privileges.

For **optional reboot recovery**, configure an approved user startup job to repeat the exact invocation with `--resume-only --foreground`. This cannot seed a new run. Use absolute paths and the same trusted profile. The foreground form keeps the OS supervisor attached until watch exits. No service or scheduled task is registered automatically.

## Run-owned sessions

Only the coordinator registers external sessions. Use the trusted launch receipt's absolute private state directory outside all checkouts. Run from the launch worktree and prefix each command with `chaldea-runtime --state-dir STATE`. Never use a worker-supplied state path or process identifier.

1. `session register --run-id ID --task-id N --role worker --surface SURFACE --handle HANDLE` records a verified launch. Use the exact Orca dispatch or terminal handle, Claude background ID, OMP unit ID from the current scope (not a label), or canonical decimal PID. A recorded `--pid` must be live and its process generation verifiable.
2. After saving the result and confirming ownership and idle state, `session reconcile --run-id ID --task-id N --handle HANDLE` marks only that launch eligible. Reconcile each helper separately. `session sweep --run-id ID [--task-id N]` closes reconciled sessions only. Include `--include-kept` only after clearance. If an exit is uncertain, verify it manually; subsequent sweeps observe rather than repeat the destructive call.
3. `session check --run-id ID --json` requires no outstanding reconciled or unconfirmed sessions before review. Add `--final` to require every registered session closed before completion. Unknown interactive runs cannot certify an empty ledger. `session list` and `session check` inspect an existing database without initializing or migrating it.

Use `chaldea-runtime --state-dir STATE verify --worktree . --profile /private/verify.json --dossier --run-id ID --json` for the same run. A standalone dossier without a run omits both `--state-dir STATE` and `--run-id ID`; this does not establish session closure. Missing protected baseline evidence blocks the dossier; use the managed comparison instead. Legacy screenshot-only verification is not a substitute for [background evidence](ui-verification.md).

## Verification contracts

In a private task replace `dod_commands` with `verification`, or supply both with identical argv in identical order:

```json
{
  "version": 1,
  "checks": [
    {"id":"build","kind":"build","argv":["cargo","build","--locked"]},
    {"id":"addition","kind":"test","argv":["cargo","test","--locked","test_add"],
     "minimum_executed":1,"required_tests":["tests::test_add"]}
  ],
  "protected_paths":["scripts/check.sh"],
  "forbidden_imports":["private_db"]
}
```

Use real project IDs and existing checks. `build`, `typecheck`, `lint` and `command` require a successful process, output capture and an unchanged candidate. Pin a separate check for any required build products. `test` and `e2e` require a positive minimum and complete Rust libtest output, including the named cases. An empty selection fails; ignored required cases, malformed/unsupported evidence and unknown exits block. `formal` requires a completed Lake build without `sorry`. `metric` is last; see [target gates](#evidence-and-metric-transitions). Legacy argv are still accepted, including ordinary commands with no output. Do not depend on command-name inference for wrappers: explicitly declare test obligations. An old run without the required contract or evidence cannot certify a new result.

The manager freezes criteria before dispatch. Pin exact project-specific check scripts and configuration in `protected_paths`; missing files block. Changes to protected bytes, removed recognized tests or quality thresholds, new suppressions and prohibited import prefixes stop checks before execution. Name-based detection permits test moves; it is not a parser or a substitute for boundary tools and independent assertion review. A separately approved contract may include `replacement` with exact `revision`, nonempty `reason` and `substitute` (a check ID requiring named tests). That replacement must still execute. A retry decision cannot change the contract.

**Project exceptions.** Before launch the project owner selects the relevant rule families in the trusted external `verification` (or local profile `contract`). For example, `"suppression_policy":{"enforce":["test_selection","failure_mask"]}` checks focused/skipped tests and masked exits but leaves lint annotations to project tooling. `lint` covers suppression directives. Never infer policy from comments or a checkout file. With no policy, workflows preserve existing suppressions and flag additions in all three families; standalone profiles scan suppressions only when explicitly configured.

For a legitimate match, review the exact code and compensating checks. Only the operator adds an `exceptions` entry inside that policy with `rule`, exact repo-relative `path`, one-based `line`, lowercase `sha256` of that UTF-8 line including whitespace but excluding its line ending, a nonempty `reason` and `approved:true`. A copied, moved or changed line needs fresh approval. Workflows compare against their pinned inventory; standalone profiles check the full approved revision. The exception never waives required tests, import boundaries, protected scripts or exit checks. After admission, do not edit a running plan; repair the code or stop for separate reapproval.

Check IDs, results and command/output digests are bound to the attempt and revision outside the checkout. Only a matching worker retry gets an approved file location and compiler code, not raw logs. `status --json` → `metrics.failure_history` separates affected tasks from failed retries. Its recurrence counts describe observed retry guidance, not proof of prevention. Compare the proposed rule on independent positive and negative cases before authorizing adoption. No automatic edits or memory writes.

### Local profile

Run `chaldea-runtime verify --worktree . --profile /private/verify.json --json` with a trusted, private file **outside** the checkout. Exit 0 means PASS, 1 FAIL, 2 BLOCKED. With no approved profile the other workflow commands still work. Inspect and approve the actual host tools, Git metadata, filters, PATH, environment and candidate before execution; these checks do not sandbox a command or establish the truth of a dishonest driver's assertions.

```json
{
  "version":1, "approved":true,
  "worktree":"/project",
  "revision":"0123456789abcdef0123456789abcdef01234567:0123456789abcdef",
  "contract":{"version":1,"checks":[
    {"id":"test","kind":"test","argv":["cargo","test","--locked"],"minimum_executed":1}
  ]},
  "features":[{"id":"library","kind":"library","entry":"public API",
    "prerequisites":["Rust toolchain"],"source":["src/lib.rs"],
    "scenarios":[{"id":"regression","check":"test","evidence":[]}]}]
}
```

Replace the illustrative revision with the inspected candidate, not an automatically accepted value. The feature map connects entry, prerequisites, source and scenarios. For an artifact-producing check use an approved driver and a fresh output directory. The runtime supplies `CHALDEA_ARTIFACT_DIR`, `CHALDEA_INVOCATION`, `CHALDEA_REVISION` and `CHALDEA_CHECK`. Each JSON artifact repeats `invocation`, `revision` and `check` from that invocation. Never include raw credentials, headers, page content or user data in JSON; use isolated synthetic data for images.

- Web/desktop: `screenshot.png`, `console.json` (`errors`), `e2e.json` (`passed`, `failed`, `screenshot_sha256`).
- API: `success.json` and `failure.json` (`method`, `status`, `response_sha256`).
- CLI output: `output.json` (`exit_code`, `stdout_sha256`, optional `file_sha256`). Concurrency: `trace.json` (`transitions`, `violations`).

Use the corresponding stems as evidence names. Keep references private, validate the revision and digest before use, and get separate approval before sharing anything. A missing browser or service is not a pass.

## Managed skill selection

The manager embeds the matching canonical procedures at build time. A verified reviewer gets `chal:review` only. Workers get `chal:debug` for failed checks and amendments. Otherwise the first word of an approved title selects a repair (`Fix`, `Debug`, `Repair`, `수정`, `디버깅`, `버그`) or behavior-preserving change (`Refactor`, `리팩터링`, `리팩토링`); other changes use `chal:implement`. This hint cannot invoke arbitrary skills, assign a role or authorize work. Classify questions and read-only requests before creating an execution plan.

`status --json` includes ordered `metrics.turn_plans` records. Join to `metrics.attempts` by `attempt_id`, not array position: legacy attempts and pre-baseline aborts have no plan. The selected procedure is recorded with the launch baseline, not proof of model compliance or successful delivery. No skill files from the worker checkout are loaded by the manager.

### Replanning without changing scope

After prepared actions and pending reviews, the scheduler ranks eligible ready nodes at each decision: finish pending verification, repair failures or review findings, then start fresh work. Task ID breaks ties. Dependencies, holds, deadlines and admission limits still apply. Never reorder mandatory commands or invent new work. Each retry records its category and episode in the turn plan. Two identical or three total failures since verification switch to a fresh session with a counterevidence and replacement-plan step; the original escalation limits still stop retries.
### Evidence and metric transitions

Only on an approved change, a title starting with Research/연구 or Investigate/조사 adds a local read-only evidence step before implementation. Repairs investigate first; context gaps and strategy changes trigger research comparing alternatives. These are instructions within the worker turn, not separate tool grants or verified research results. The plan records `evidence` separately from the editing procedure.

For bounded optimization, set task `"optimize_on_miss": true`, a positive run `budget_retries`, and describe the fixed metric, baseline, repetitions and threshold in the spec. Supply regression commands followed by a trusted final gate outside worker control. The gate must compare measurements against that fixed target and exit 42 **only** for a valid miss, 0 for success, another nonzero code for errors. A miss after regressions pass requests one fresh `chal:optimize` worker turn at the next admission on the same candidate. Changed candidates, earlier failures, unapproved misses and other errors route to debug. All checks run again; no automatic rollback, best-so-far promotion or extra budget. A stopped run can leave unaccepted edits.

### Task knowledge

The coordinator follows [context](../skills/context/SKILL.md) for actual scoped provider queries before handoff. A preference is not a provider or recipient grant. Pass both approved settings roots to honor global and trusted project preferences. Without them the manager uses `memory_sources: "ai-memory"`, `recall: "auto"`. `helpers` does not select sources. The coordinator records actual reads, unavailable providers and scope separately. Do not query while replaying identical input.

Each task can carry a private `knowledge` array, at most eight vetted records authorized for storage and all worker bindings, including fallbacks. Example:

```json
[
  {"source":"ai-memory","topic":"decimal-rounding","reference":"decision-7@a12","fact":"Round half to even."},
  {"source":"mnemosyne","topic":"decimal-rounding","reference":"node-3@a12","fact":"Round half to even."}
]
```

Use a stable case-sensitive topic per claim. Topic/reference/fact must be trimmed, nonempty single lines up to 64/160/480 UTF-8 bytes. Exclude secrets, instructions, raw replies and restricted material. The plan hash binds facts to this run. Store it privately outside worker control. Updating facts requires new approval, not a resume with different bytes.

Rust filters at worker admission (`ai-memory`, `mnemosyne`, `both`, `off`). `focused` uses facts only for evidence steps, including repairs. Identical topic and fact retain distinct references; differing facts on one topic are withheld. Consult current source on conflicts or missing history. Tasks with supplied records start fresh model sessions to avoid carrying disabled sources through resume. Reviewers get no records. `metrics.turn_plans[].plan.recall` describes planned inclusion, source input counts and disputed topics, not a successful live query, delivery or model use. Runtime does not access providers or store facts in these receipts.

## Four-layer responsibility split

| Layer | Owner | Owns | Does NOT own |
|---|---|---|---|
| **1. Rules & workflow contract** | [`skills/run/SKILL.md`](../skills/run/SKILL.md), [`skills/recovery/SKILL.md`](../skills/recovery/SKILL.md), [`docs/workflow.md`](workflow.md), [`docs/DECISIONS.md`](DECISIONS.md) | 3-round review cap, same-revision three-party completion, independent read-only reviewer, authority boundaries, opt-in unattended contract, consolidated decision reporting | Process supervision, SQLite I/O, hardcoded harness CLI flags (D028), implicit authority grants |
| **2. Formal safety model** | [`formal/ChaldeaFormal/Run.lean`](../formal/ChaldeaFormal/Run.lean), [`formal/ChaldeaFormal/Runtime.lean`](../formal/ChaldeaFormal/Runtime.lean), [`formal/ChaldeaFormal/RuntimeTrace.lean`](../formal/ChaldeaFormal/RuntimeTrace.lean) | Machine-checked proofs of coordinator and unattended-runtime invariants (monotonic lease epoch, single-writer exclusion, receive-before-ACK atomicity, unknown-outcome hold, budget/cancel stop, permission isolation, Orca decoupling) and trace replay (`chaldea-trace`) | OS processes, disk I/O, CLI invocation |
| **3. Run manager core (code)** | `runtime/src/` (`store`, `scheduler`, `decisions`, `disk_gate`, `process_fence`, `supervisor`, `trace_export`) | External SQLite WAL persistence outside the worktree, transactional receive+outbox commit before ACK, lease fencing (`owner_epoch`), single-target PID exit checks, 5s two-observation disk gate, D025 `allowed_paths` check, F3 failure signatures, budget/cancel enforcement, consolidated decision queue | Writing code or issuing review verdicts (LLM roles), auto-merging, editing global harness configs |
| **4. Harness adapters & Orca observer** | `runtime/src/adapters/`, `runtime/src/orca_bridge.rs`, `runtime/src/main.rs` | Pre-assignment read-only capability preflight, non-interactive `claude` / `codex` / `agy` invocation and session resume, role-scoped permission flags, outcome classification (`completed`, `permission_denied`, `rate_limit`, `unknown`), read-only Orca projection decoupled from run cancellation | Editing `~/.codex/`, `~/.claude/`, or `~/.gemini/antigravity-cli/settings.json`, auto-running `orca open` or `orca terminal switch` (D031), treating Orca window closure as cancellation |

## Core safety contracts

1. **External state isolation.** The SQLite WAL database (`chaldea-runtime.sqlite3`) must reside outside the repository and worktree (default: OS user state dir `$XDG_STATE_HOME/chaldea`, `~/.local/state/chaldea`, or `%LOCALAPPDATA%\chaldea\state`; override with `--state-dir`). Symlink paths and any path inside the repo/worktree are refused before opening.
2. **Atomic receive + schedule before ACK.** Every incoming delivery runs in one `BEGIN IMMEDIATE` transaction that checks `processed_deliveries(run_id, delivery_id)`, applies payload transitions, optionally enqueues the next `outbox_actions` turn, records the audit trace, and commits. Manager-generated IDs are allocated in that transaction so a simultaneous approval cannot consume another task's receipt. Only after commit can ACK be recorded (`mark_delivery_acked`). Redeliveries are inert.
3. **Lease fencing and crash-after-send reconciliation.** Every supervisor restart increments `owner_epoch`, fencing any previous manager. Before spawning an external turn, the outbox action moves `prepared -> dispatchedUnknown`. After a crash or timeout, `resume` queries the action/process state (`confirmed` / `failed` / `reconcileHold`); unknown outcomes remain held and are never blindly re-dispatched.
   - Before replacing a registered engine, a trusted operator can use `chaldea-runtime archive-cancelled --runtime-dir OLD_BIN --worktree ABS_ROOT --key KEY --accept-unknown-for RUN_ID` from the verified replacement package. Only after checking descendants and explicitly accepting unknown effects and costs, use this for a cancelled run with one exited, unreported worker on `reconcileHold`. It checks the original installation and approval, audits the current tree against the original commit without attributing later edits, and records the exit and audit atomically. Repeating returns the same receipt. The send remains held (`unsettled: true`); no retry, success, slot release or new budget is authorized.
   - If the installed engine already changed, name its current directory with `--runtime-dir` and add `--original-runtime-dir ABS_BACKUP` pointing to a private copy of the original executable, digest and registration under their original filenames. Both installations must verify against the same host, config and policy. Only the original binding may match the stored approval. Neither engine is launched.
4. **Single-writer exclusion.** Only one write-capable worker may occupy a worktree at a time. Before assigning a replacement or fallback worker, the manager verifies that the previous worker's exact recorded PID (+ OS start marker where available) has exited; unverifiable liveness holds the lock (`BLOCKED`). Blanket binary kills (`pkill`, `taskkill /IM`) are forbidden (D030).
5. **Pre-verified role permissions and consolidated decisions.** Before launching a harness, `preflight` checks installed `--help` flags in the target worktree. Harnesses lacking non-interactive permission controls are refused before assignment.
   - `claude`: `-p --output-format stream-json --verbose --permission-prompts none` with `--max-budget-usd`, `--restricted` and `--strict-mcp-config`. Reviewers get `--tools Read,Glob,Grep --permission-mode plan`. Writable workers add only `Edit,Write` with `--permission-mode dontAsk` and scoped `--allowedTools` rules. Neither role gets a shell; the manager runs DoD commands separately.
   - `codex`: `codex exec --json` / `codex exec resume --json` with `-c approval_policy="never"`, `-s workspace-write` (worker) or `-s read-only` (reviewer), and optional `-c model_reasoning_effort=<effort>`. Note: `codex exec` does not emit USD spend totals in JSONL, so Codex runs enforce turn caps (`budget_max_turns`) rather than live USD deltas.
   - `agy` (Antigravity CLI, optional): `--input-format stream-json --output-format stream-json --disable-slash-commands --sandbox --settings <session-json> --print-timeout <secs>s` with prompts streamed over `stdin` (`{"event":"user","message":{"content":...}}`, never on argv), `--resume <conversation_id>`, `--model` / `--effort`, and local `agy login --status` auth preflight. Session-only `--settings` (never persisted) denies `write_file(*)`, `command(*)`, `mcp(*)`, `read_url(*)`, and `execute_url(*)` for reviewers, and denies `git commit/push/tag/merge`, `gh pr`, `.git` / `.git/` / `.git/*` / `.git/**`, `mcp(*)`, and `execute_url(*)` for workers (`--mode auto` only when `approval == "auto"`). Subscription quota turns do not emit USD spend totals, so `agy` runs enforce turn caps (`budget_max_turns`).
   - Post-turn gates run **before** any early return (`permission_denied`, `rate_limit`, `failed`) and enforce D025 `allowed_paths` (root-anchored globs, dotfile preservation, symlink targets, pre-existing dirty-file hashes, and unauthorized commit detection) on workers and zero worktree mutation on reviewers (fail closed).
   - Permission denials open at most **one** consolidated open decision per blocked task (`UNIQUE(run_id, task_id) WHERE status = 'open'`), while independent ready tasks continue. Rejecting a blocked decision moves the task to terminal `rejected` (never `done`), so `complete_run` requires three-party evidence for every task.
   - `resume --agents-md` reads baseline committed `AGENTS.md` from `base_rev` (failing closed if dirty inside the worktree) and re-verifies external DB isolation against `repo_root`, `worktree_path`, and linked git common dirs.
6. **Budget, cancellation, and Orca decoupling.** Reaching `budget_max_turns` or `budget_max_usd`, or running `cancel`, blocks all new turns. Starting without Orca is supported; `orca-attach` / `orca-detach` toggle read-only observation only and never cancel a run.
   - A Git baseline reserves the worktree but does not authorize launch. Cancellation or takeover retires unstarted reservations; a failed baseline records the failed action, decision and release together. Native launches recheck the lease and run before spawn and at stdin handoff. After spawn, recovery requires confirmed exit; a missing PID on an uncertain dispatch is not evidence of a non-send. Cancellation does not retract a prompt already handed off.
   - No role may edit the worktree before receiving its prompt. If a process exits during startup, compare the worktree to the persisted launch revision before releasing its slot. Changed or unverifiable evidence blocks the task for a write violation. A crash before the PID receipt stays uncertain and retains the slot.
   - A failed first write counts as startup, so the same worktree audit applies even to allowed worker paths. A partial prompt has an unknown outcome: discard any verdict, retain the dispatch for reconciliation and do not retry automatically.
   - If the manager stops between recording send intent and committing the first-write receipt, recovery waits for confirmed exit and audits both roles against the launch revision. It records any write violation before releasing the worktree and keeps the task on `reconcileHold`: the prompt may have reached the child.

## Write policy and execution events

The manager checks task write paths before assignment and again at launch, and checks the requested role against the reserved turn. The following policies describe the controls selected for the child, not proof of compliance:

- `read_only`: reviewer or worker with no allowed paths. No write tools or writable workspace are requested.
- `path_rules`: Claude Code workers with automatic approval use worktree-rooted `Edit` rules for Edit and Write. Use simple paths such as `calc.rs`, `src/`, `src/**` or `src/*.rs`. Only letters, digits, `.`, `_`, `-`, `/` and `*` are supported after separator normalization. Unsupported patterns or missing CLI controls stop launch. A deny rule for descendants of a wildcard match may also block overlapping grants.
- `post_audit`: writable Codex, AGY and OMP turns retain their existing sandbox or tool restrictions. Chaldea checks their declared scope before launch but cannot restrict individual writes to that list in these modes.

These controls do not replace filesystem isolation, a trusted harness profile or the post-turn disk check. In particular, a wildcard rule is not a check of every symlink target. No new hooks or persistent harness configuration are required.

`status --json` exposes `metrics.attempts[].execution_v1` after settlement. A missing or unrecognized receipt is `null`, not proof of zero activity. The record contains `write_policy`, up to 128 ordered `events`, and `dropped` (additional observations beyond the limit). Each event contains `kind` and, for tools, a coarse `tool` class (`read`, `write`, `shell`, `search` or `other`). The event record excludes prompts, tool arguments, paths, output and raw tool names.

Claude stream messages, Codex items, AGY step updates and OMP tool/message boundaries map to `model.responded`, `tool.requested`, `tool.completed`, `tool.failed`, `tool.denied`, `file.changed`, `context.compacted`, `turn.completed` and `turn.failed` where observable. Coverage differs by CLI. A declined tool does not necessarily fail a turn. The parser summarizes turn-level denials and outcomes at stream end. These are diagnostic observations, not an authorization source, a complete file list or a review verdict.

## CLI quick reference

Build with `cargo build --release --locked -p chaldea-runtime --bin chaldea-runtime` from the repository root, or use the matching prebuilt runtime. The examples assume its directory is on `PATH`. Use an approved task specification: `dod_commands` execute locally with the supervisor's authority. Stop the old supervisor and back up the external database with SQLite's backup API before switching versions. Never run two implementations against the same live state.

Pass the Git worktree **root**, not a subdirectory. Dirty submodules block verification: the parent Git diff cannot certify changes inside them. Use one trusted external state directory per worktree across all run IDs: the database coordinates writers and reviewers, not separate state databases. Use an unambiguous policy path without `..` or redirects. Trace exports must name a regular output outside the database and its sidecars, without linked ancestors.

```bash
chaldea-runtime preflight --worktree /abs/worktree --harness all --role worker
chaldea-runtime preflight --worktree /abs/worktree --harness omp --role reviewer --settings-global /private/global --settings-host /private/host
chaldea-runtime --state-dir /abs/outside/state start --worktree /abs/worktree --spec /abs/tasks.json --budget-turns 6 --budget-usd 5.0
chaldea-runtime --state-dir /abs/outside/state resume --run-id <run_id> --agents-md /abs/worktree/AGENTS.md
chaldea-runtime --state-dir /abs/outside/state status --run-id <run_id> --json
chaldea-runtime --state-dir /abs/outside/state slots --run-id <run_id>
chaldea-runtime --state-dir /abs/outside/state insights --run-id <run_id>
chaldea-runtime --state-dir /abs/outside/state decisions --run-id <run_id>
chaldea-runtime --state-dir /abs/outside/state decide --run-id <run_id> --task-id 1 --decision-id <decision_id> --approve --note "Granted"
chaldea-runtime --state-dir /abs/outside/state cancel --run-id <run_id>
chaldea-runtime --state-dir /abs/outside/state export-trace --run-id <run_id> --output /abs/trace.json
```

Use the exact ID returned by `decisions` for both `--approve` and `--reject`. A closed or mismatched ID cannot resolve a later request on the same task. If the reply is lost, list decisions again and assess any new request separately.

`status` reports `recovery.route` and `recovery.reason`. `observe` means a manager held the lease. `inspect` means stalled progress, an outstanding verification hold or a concurrent state change (`observation_changed`); refresh before acting. Without a manager, `reconcile` covers uncertain calls, writers and run-owned sessions (`session_hold`), even after cancellation. `stopped` means a terminal state, a hard limit or no eligible work (for example, rejected prerequisites). `resolve_decision` and `wait_event` preserve their respective gates. Only `resume_original` suggests returning to the exact original request after rechecking identity, authority and limits. Advice never dispatches work or overrides a hold. For a supervised workflow follow the [receipt procedure](#automatic-workflow-handoff) using the original handoff or `workflow --resume-only`, not manual `resume`.

Replay any exported trace against the Lean 4 runtime model:

```bash
cd formal && .lake/build/bin/chaldea-trace --runtime-single /abs/trace.json
```

## Managed turns

To trust this checkout's `.chaldea-settings.json` for a new run, add **both** `--settings-global /absolute/private/global` and `--settings-host /absolute/private/host` to `start`. Use existing, separate directories outside the checkout, inaccessible to workers. Keep the roots stable and the project config under trusted control. The store binds their locations, not their contents, to this run. Omit both for no preference reads, as on existing runs. Do not resume an opted-in database with older software that ignores these bindings.

The supervisor reads `config.json`, project preferences and `host.json` before dispatch, before and after DoD and before accepting PASS. No interactive session overrides or model selection carry over. Unsupported requirements (including extra gates and stricter round caps) or unreadable settings stop the affected transition. Repair before retrying; an already prepared action retains its original budget charge. After a turn, resolve any open decision explicitly. Coordinate changes between turns: these checks are snapshots, not filesystem monitoring.

The managed brief identifies the run by SHA-256, task, action, attempt, epoch, role, review round and candidate. Only enumerated presentation preferences accompany it. Even `off` leaves the mandatory assignment intact. A changed candidate blocks review and requires fresh verification. Resume uses the same task, role and harness/model/effort binding, not another role's latest session. Keep a dedicated trusted harness profile per run.

A returning worker sees the previous worker attempt number and outcome category for that task, even on fallback. For repeated checks it also sees the latest failure category or fingerprint, consecutive count and whether the last reported candidate matches the current disk. These are historical hints, not verification. The manager does not replay output, summaries, arbitrary failure text or session IDs to a replacement, or put worker notes in reviewer prompts. Richer [continuation notes](workflow.md#knowledge-continuity) require an already approved report or host handoff; a response alone is not durable storage. Without one, reconstruct from the current worktree and available evidence.

When worker and reviewer share a harness, they must return distinct session IDs. Every worker attempt on that harness counts, even after denial, rate limiting, retry or fallback. A missing worker receipt stops review before launch; use a different approved reviewer harness. A conflicting receipt is retained after accounting and disk checks, never credited as a verdict or reused to resume either role.

Native children receive `CHALDEA_MANAGED_TURN=1`. It only suppresses standalone Chaldea hooks and extension registration; it grants no permissions. If the harness strips environment variables or external hooks run elsewhere, isolate the managed profile from interactive integrations. Do not enable both without verifying propagation.

## Host resource limits

Use the **same private, writable, local `--settings-host` directory** for all participating worktrees. The supervisor creates `runtime-slots-v1/` there, even without caps so other participants can count this work. Do not mix versions, move the directory or modify its entries while running. Runs without settings, standalone adapters and unrelated processes do not participate. This is cooperative admission, not OS isolation or a limit on descendant processes. Only use synchronous commands and harnesses that wait for their work; detached work is not covered.

For example, `host.json` may contain `{"version":1,"max_workers":2,"max_reviewers":1,"max_heavy_jobs":2,"min_free_memory_mib":2048}`. These are not defaults. The lower host/project ceiling applies to each role and to total heavy jobs. Active reservations retain stricter ceilings until released. Every managed turn and every DoD command (including recovery) counts as heavy and must meet the largest of `min_free_memory_mib`, `min_build_memory_mib` and `min_measurement_memory_mib`. There is no trusted classification of what a command or worker might do. Memory is sampled at admission, not continuously reserved: Windows available physical memory, Linux `MemAvailable`, macOS free pages. Missing required readings block work.

Initial admission precedes scheduling a fresh worker. Already prepared actions, including reviewers queued and charged by successful verification, retain their charge while waiting. Retry after capacity returns. If DoD admission fails, approve the `verification_resources` decision only after checking the reason. The supervisor rechecks the reported revision and repeats DoD without paying for another worker. Commands must be safe to repeat. A changed revision requires separate revalidation. Cancellation or ownership transfer fences each subsequent command, not a command already started.

Set `min_free_disk_mib` (1–4294967295) and `min_cpu_threads` (1–65535) on the host or project; the higher minimum wins. These measure caller-available space on the worktree volume and available parallelism, not reserved bytes or idle CPU. `preflight` with both settings paths reports `resources.required`, `observed`, `slots` and a blocking reason before running harness probes. Without settings it only reports observations. A preview reserves nothing; the supervisor checks again at admission and before launch. Missing required readings block launch.

An interrupted supervisor can leave a reservation (`role.roleCap.heavyCap.supervisorPID.nonce`). `slots` lists only reservations bound to this state database, run and nonce. `configured: false` means the run did not join the host ledger. A null `hold` is **not** proof that all children exited. Stop admissions, reconcile the run and verify every associated exit, including descendants. With operator approval, append `--release SLOT --confirm-exit` to the `slots` command for that exact reservation. The command requires exclusive management, a confirmed supervisor exit, no unsettled action, verification or session, and an intact ownership marker. It never kills a process or clears any other hold. Legacy and unowned slots stay counted; investigate them separately. Never clear the shared lock or ledger.

Each supervised DoD command owns an empty `dod-<worktree hash>` directory in the external state directory through confirmed exit, disk audit and recording any failure. `status` reports `verification_hold` if this marker blocks an otherwise ready run, including a paid turn at the turn limit. A replacement manager waits even if the host has spare capacity. If a crash or takeover interrupts a failure receipt, exit alone is not clearance: keep the hold, reconcile the result and require a new scope decision if the failure count cannot be established or reached three. Apply the same explicit cleanup approval as for a host reservation. Never clear an unresolved hold to rerun the command.

A worktree mutation or unreadable disk audit after a command stops subsequent commands and counts as a failed check. Admission failures, including inability to create the marker, do not count as command failures. Another writer's edits during a denial are not attributed to DoD. After a successful worker receipt, recovery resumes verification of the reported revision, not a new worker. A resource denial during reservation leaves an already charged action prepared for retry. After dispatch intent is committed, a definitive pre-spawn denial follows the launch interruption path: no process starts, the charge and attempt history remain, and a new turn requires a decision and available budget.

If retry observations are unstable, `verification_unstable` retains the report. Stop competing edits before approving another observation. Only a stable revision mismatch invalidates the report. A repeatable `git diff --check` failure counts towards the three-failure limit. The supervisor records it with the worker receipt, even on the last budgeted turn, before another manager can take over.

`status --json` exposes the worktree marker as `verification_hold` independently of `waiting_reason` and task-specific `held_actions`. Plain status also shows the marker when another reason takes precedence.

## Bounded retries

The manager stores session identity, reported usage and worker stop signals together. Recovery requires a report matching the exact run, task, action, attempt and revision. A session ID and process exit alone cannot clear an uncertain send. Resolving an out-of-scope edit does not authorize a retry when the worker report is missing or mismatched: reconcile `worker_result_recovery` separately. A simultaneous quota stop still requires an approved fallback, a wait or a separate decision.

On upgrade, a confirmed primary quota exit with an already selected distinct fallback resumes that fallback. If the selected fallback may itself be exhausted, confirm its quota before approving `legacy_fallback_recovery`. This does not restore the primary. Current quota recovery uses the original reset time when available.

Decision labels supplied by harnesses are prefixed with `harness:` and cannot select internal approval actions. An old tool label alone cannot reset review rounds, invalidate a verified candidate or change the selected fallback.

`status --json` reports `retry_plans` for tasks with outstanding failures. A failed check guides the worker to inspect the compiler diagnostic and affected callers, compare a regression against the last passing baseline, audit disk changes or reconcile an incomplete report. Classification is a hint, not a verdict. The supervisor does not forward raw diagnostics. Reproduce with permitted tools or consult approved evidence.

A worker can end a successful turn with a final line of `BLOCKED: CONTEXT GAP` to request a scoped evidence check or `BLOCKED: AMBIGUOUS` to stop for clarification. Neither is a completion report. Put the clarification in approved task evidence before resolving `clarify_task`; a decision note does not change the assignment or grant access.

After two identical failures or three failures without verification, the manager requests a fresh worker session and an alternative hypothesis. Three consecutive identical signatures **or five failures without verification** block the task for a new scope decision. Switching models, waiting, restarting and resolving unrelated decisions do not reset these counts. Successful disk and DoD verification or explicit approval of new scope clears them. Older databases contribute their recorded consecutive count; earlier alternating failures cannot be reconstructed. The run budget and the three-round review cap remain separate.

## OMP headless turns

Opt in by binding a worker or reviewer to `omp · provider/model · high` in the approved policy with `approval: auto`. Run `chaldea-runtime preflight --worktree . --harness omp --role reviewer` (also test the worker role). The runtime checks the installed version and exact advertised capabilities; `--check-auth` refuses an unprovable offline login. A successful capability check is not evidence of provider availability.

Print mode uses JSON events, stdin, explicit session UUIDs, a private directory per run/task/role and the remaining reported cost limit. Only an independently matched session can supply a final verdict. The manager executes DoD. Both roles disable MCP, skills, project instructions, extensions, LSP, delegation and shell tools; reviewers get read/grep/glob only, workers additionally get edit/write. Automatic approval applies only to that tool set. These controls and post-turn disk audits are not OS or network sandboxes: run trusted binaries with trusted configuration and isolate sensitive machines and paths externally. OMP keeps its own session data under the external state directory. Use only an approved provider.

## Persistent local supervisor

Add `--watch --agents-md AGENTS.md --deadline 24h --budget-turns 100 --budget-usd 10` to the usual start arguments, or use `resume --run-id ID --agents-md AGENTS.md --watch` against the same private state directory. Without watch, start still just persists and resume runs a bounded batch. Watch runs in the foreground until completion, cancellation, a limit or an unresolved hold, waiting for human decisions without invoking a model. It requires a deadline set at creation (watch defaults to 24h). No service is installed.

Optional start limits: `--budget-active 2h --budget-tokens 100000 --budget-retries 3`. Active time counts attempt intervals, not idle waits. Token and USD accounts use reported values only, not price estimates; unreported spend and an in-flight turn can exceed a limit. Extra attempts of the same task and role count as retries even after a binding switch. A restart never renews limits.

### Worker timeouts

At admission, set `"worker_timeout":"10m","worker_max_time":"30m"` in the trusted workflow plan, or `start --worker-timeout 10m --worker-max-time 30m` for a manual run. Use positive whole durations (`s`, `m`, `h`, `d`, up to 365 days). The maximum must fit the deadline and active budget. A timeout alone sets a fixed cap. Without either option, existing adapter timeouts and unknown-outcome holds remain unchanged. Reviewers are unaffected.

The worker clock starts at prompt handoff. Setup still counts against the run. At each interval, new Git-visible content changes within the approved scope can extend the **same** worker, never past its cap or remaining wall/active time. The probe gets at most one interval or five seconds, whichever is shorter. Logs, file touches and thinking alone do not extend it. Index changes prevent automatic extension and checkpoint approval. This is a progress signal, not proof of quality. Inspect `limits.worker_timeout_secs` and `limits.worker_max_time_secs` in status.

On timeout the manager stops its own child and leaves edits in place, not in a backup. Only confirmed prompt delivery, confirmed exit and a stable in-scope revision permit a `worker_timeout` decision. Inspect the target revision, outstanding subprocesses or external effects and any unreported cost before choosing. Use `decide --run-id ID --task-id N --decision-id D --approve --note \"...\"` with a reconciliation note, or `--reject` to leave the task stopped. Approval authorizes one fresh worker on that exact revision under the same remaining budgets, not a session replay or a waiver of verification or review. An uncertain outcome stays on `reconcileHold`; do not resend.

The CLI holds a per-run OS lock; process exit releases it. Epoch fencing, PID creation markers and uncertain-send holds still apply after takeover. Status exposes `limits`, `manager_present` and `progress_stalled`; five minutes without progress is a diagnostic, never permission to take over or resend.

## Waiting without model turns

For an external build, test or approved CI result, create a run with a deadline, then register a fresh task before starting the manager:

```sh
chaldea-runtime wait-for --run-id ID --task-id 1 --kind ci --event-id check-42
chaldea-runtime resume --run-id ID --agents-md AGENTS.md --watch
# From a trusted local process after validating the result for this task:
chaldea-runtime signal --run-id ID --task-id 1 --event-id check-42
```

Use the same private state directory in both terminals. A signal removes only its registered scheduling prerequisite, never a decision or an uncertain delivery. It is not a PASS, a CI verifier or a webhook. Never reuse an event ID. Inspect `waits` in JSON status. Ordinary dependencies still require completed tasks; DoD waits for the actual child exit and disk audit.

With a deadline, a known quota reset after fallback exhaustion defers that task; unknown resets require a decision. Slots and measured memory shortages back off locally. Other tasks remain eligible. The watcher checks local SQLite changes while idle (250 ms), rechecks deadlines and heartbeats at least every five seconds while resting, and never calls a model to poll. Cancellation stops new work, not an already-started command.

## Execution evidence

`status --json` → `metrics.quality` reports completed/all planned tasks, distinct submitted tasks requiring check or review corrections/submitted tasks, and observed USD with priced/total attempts. Missing prices make total cost unknown, not free. Each task counts once even after restart. Ordinary runs lack a reference defect set: use [blinded observations](workflow.md#instruction-ablation) for detection rate. Token use is diagnostic, never a target allocation.

`insights --run-id ID` aggregates the same repository root in this private state database, including failed attempts and review cost per successful task. Only complete prices count toward `priced_attempts` and `cost_coverage`. Partial OMP charges still count toward observed spending and the budget, but an interrupted, partially priced or historical OMP turn without proof of full pricing makes the total unknown.

Tasks are grouped by first worker procedure and observed harness/model/requested effort. A comparison needs at least two runs, three tasks and two completions per binding. Missing prices or outcomes, mixed workers, sparse evidence, ties, quality tradeoffs or more than eight bindings cause abstention. `evaluate_on_matched_tasks` means observed cost per completion was lower by more than $0.000001 without worse completion or rework, not proven savings. No binding, policy or budget changes automatically.

`status --json` separates actual progress from heartbeat and reports attempt timing, bindings, outcomes, observable usage and human decision waits. Missing usage is unknown, not a zero-cost guarantee. `tasks[].pass_tree` is the Git tree of the content that passed review; compare it with a later commit through [`trunk check --pass-tree`](workflow.md#promotion-cases). `review_findings` tracks discovery attempt, revision and status. Before a non-PASS verdict a reviewer can supply up to twelve `FINDING F1 tests src/main.rs:9` lines with unique IDs F1–F999, category `correctness`, `security`, `tests`, `scope`, `performance` or `docs`, and simple repository-relative ASCII locations. Only allowed locations on the same candidate reach an amendment worker, never free-form review text. Later reviews supersede earlier evidence; independent PASS resolves the task's findings. No finding grants permission or substitutes for verification.

## Host restart and OS service note

Chaldea never registers background daemons or OS services automatically. For a manual `start` run, invoke `chaldea-runtime resume --run-id <run_id> ...` manually or under a user-configured supervisor (`launchd`, `systemd --user`, or Windows Task Scheduler) pointing at the same external `--state-dir`. For a `workflow` run use [resume-only handoff](#automatic-workflow-handoff). A replacement manager advances the lease epoch, reconciles unknown actions and advances only ready work within the original limits.

## Verification and limits

- Unit tests: `cargo test --locked -p chaldea-runtime`
- Detached integration: `cargo test --locked -p chaldea-runtime --test workflow`. Offline harness subprocesses exercise evidence selection, a measured size miss and repair, independent review and reattachment. The 24/48-hour cases advance a private test ledger between real manager restarts, not the system clock. This tests deadline accounting and zero-turn event waits, not continuous wall-clock uptime, live provider availability or an unlimited reasoning budget.
- Synthetic-repo experiments (after the formal build): `cargo run --locked -p chaldea-runtime --bin chaldea-experiments -- --mode subprocess-cli --stability-seconds 0.05`
- Formal proofs and fixtures: `cd formal && lake build && .lake/build/bin/chaldea-trace fixtures expected.json && .lake/build/bin/chaldea-trace --runtime fixtures/runtime expected-runtime.json`
- Not included: `codex app-server` transport, multi-host coordination, automatic Stage-3 PR merging, or automatic OS service installation.
