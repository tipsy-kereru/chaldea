# Optional single-host unattended orchestration runtime (Issue #9 / D032)

This document defines the responsibility split, code contracts, and operating rules for Chaldea's **optional** single-host unattended run manager (`runtime/src/`). Like [`formal/`](../formal/README.md), it is an opt-in component and is **not** installed or started automatically by [`install.sh`](../install.sh).

## Four-layer responsibility split

| Layer | Owner | Owns | Does NOT own |
|---|---|---|---|
| **1. Rules & workflow contract** | [`skills/run/SKILL.md`](../skills/run/SKILL.md), [`skills/recovery/SKILL.md`](../skills/recovery/SKILL.md), [`docs/workflow.md`](workflow.md), [`docs/DECISIONS.md`](DECISIONS.md) | 3-round review cap, same-revision three-party completion, independent read-only reviewer, authority boundaries, opt-in unattended contract, consolidated decision reporting | Process supervision, SQLite I/O, hardcoded harness CLI flags (D028), implicit authority grants |
| **2. Formal safety model** | [`formal/ChaldeaFormal/Run.lean`](../formal/ChaldeaFormal/Run.lean), [`formal/ChaldeaFormal/Runtime.lean`](../formal/ChaldeaFormal/Runtime.lean), [`formal/ChaldeaFormal/RuntimeTrace.lean`](../formal/ChaldeaFormal/RuntimeTrace.lean) | Machine-checked proofs of coordinator and unattended-runtime invariants (monotonic lease epoch, single-writer exclusion, receive-before-ACK atomicity, unknown-outcome hold, budget/cancel stop, permission isolation, Orca decoupling) and trace replay (`chaldea-trace`) | OS processes, disk I/O, CLI invocation |
| **3. Run manager core (code)** | `runtime/src/` (`store`, `scheduler`, `decisions`, `disk_gate`, `process_fence`, `supervisor`, `trace_export`) | External SQLite WAL persistence outside the worktree, transactional receive+outbox commit before ACK, lease fencing (`owner_epoch`), single-target PID exit checks, 5s two-observation disk gate, D025 `allowed_paths` check, F3 failure signatures, budget/cancel enforcement, consolidated decision queue | Writing code or issuing review verdicts (LLM roles), auto-merging, editing global harness configs |
| **4. Harness adapters & Orca observer** | `runtime/src/adapters/`, `runtime/src/orca_bridge.rs`, `runtime/src/main.rs` | Pre-assignment read-only capability preflight, non-interactive `claude` / `codex` / `agy` invocation and session resume, role-scoped permission flags, outcome classification (`completed`, `permission_denied`, `rate_limit`, `unknown`), read-only Orca projection decoupled from run cancellation | Editing `~/.codex/`, `~/.claude/`, or `~/.gemini/antigravity-cli/settings.json`, auto-running `orca open` or `orca terminal switch` (D031), treating Orca window closure as cancellation |

## Core safety contracts

1. **External state isolation.** The SQLite WAL database (`chaldea-runtime.sqlite3`) must reside outside the repository and worktree (default: OS user state dir `$XDG_STATE_HOME/chaldea`, `~/.local/state/chaldea`, or `%LOCALAPPDATA%\chaldea\state`; override with `--state-dir`). Symlink paths and any path inside the repo/worktree are refused before opening.
2. **Atomic receive + schedule before ACK.** Every incoming delivery runs in one `BEGIN IMMEDIATE` transaction that checks `processed_deliveries(run_id, delivery_id)`, applies payload transitions, optionally enqueues the next `outbox_actions` turn, records the audit trace, and commits. Only after commit can ACK be recorded (`mark_delivery_acked`). Redeliveries are inert.
3. **Lease fencing and crash-after-send reconciliation.** Every supervisor restart increments `owner_epoch`, fencing any previous manager. Before spawning an external turn, the outbox action moves `prepared -> dispatchedUnknown`. After a crash or timeout, `resume` queries the action/process state (`confirmed` / `failed` / `reconcileHold`); unknown outcomes remain held and are never blindly re-dispatched.
4. **Single-writer exclusion.** Only one write-capable worker may occupy a worktree at a time. Before assigning a replacement or fallback worker, the manager verifies that the previous worker's exact recorded PID (+ OS start marker where available) has exited; unverifiable liveness holds the lock (`BLOCKED`). Blanket binary kills (`pkill`, `taskkill /IM`) are forbidden (D030).
5. **Pre-verified role permissions and consolidated decisions.** Before launching a harness, `preflight` checks installed `--help` flags in the target worktree. Harnesses lacking non-interactive permission controls are refused before assignment.
   - `claude`: `-p --output-format stream-json --verbose --permission-prompts none` with `--max-budget-usd`; reviewers run strictly isolated via `--restricted --strict-mcp-config --tools Read,Glob,Grep --permission-mode plan` and `--disallowedTools Edit Write NotebookEdit Bash PowerShell WebFetch WebSearch Agent`.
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

## CLI quick reference

Build with `cargo build --release --locked -p chaldea-runtime --bin chaldea-runtime` from the repository root, or use the matching prebuilt runtime. The examples assume its directory is on `PATH`. Use an approved task specification: `dod_commands` execute locally with the supervisor's authority. Stop the old supervisor and back up the external database with SQLite's backup API before switching versions. Never run two implementations against the same live state.

Pass the Git worktree **root**, not a subdirectory. Dirty submodules block verification: the parent Git diff cannot certify changes inside them. Use one trusted external state directory per worktree across all run IDs: the database coordinates writers and reviewers, not separate state databases. Use an unambiguous policy path without `..` or redirects. Trace exports must name a regular output outside the database and its sidecars, without linked ancestors.

```bash
chaldea-runtime preflight --worktree /abs/worktree --harness all --role worker
chaldea-runtime --state-dir /abs/outside/state start --worktree /abs/worktree --spec /abs/tasks.json --budget-turns 6 --budget-usd 5.0
chaldea-runtime --state-dir /abs/outside/state resume --run-id <run_id> --agents-md /abs/worktree/AGENTS.md
chaldea-runtime --state-dir /abs/outside/state status --run-id <run_id> --json
chaldea-runtime --state-dir /abs/outside/state decisions --run-id <run_id>
chaldea-runtime --state-dir /abs/outside/state decide --run-id <run_id> --task-id 1 --approve --note "Granted"
chaldea-runtime --state-dir /abs/outside/state cancel --run-id <run_id>
chaldea-runtime --state-dir /abs/outside/state export-trace --run-id <run_id> --output /abs/trace.json
```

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

An interrupted supervisor or uncertain child exit can leave a reservation (`role.roleCap.heavyCap.supervisorPID.nonce`). Never infer exit from age or a PID alone. Stop admissions, reconcile the owning run, confirm all associated processes exited and obtain operator approval before removing **only** the identified empty slot directory. If ownership is unclear, keep it and investigate. Never remove the shared lock, clear the ledger or override a pending decision to force progress.

Each supervised DoD command owns an empty `dod-<worktree hash>` directory in the external state directory through confirmed exit, disk audit and recording any failure. `status` reports `verification_hold` if this marker blocks an otherwise ready run, including a paid turn at the turn limit. A replacement manager waits even if the host has spare capacity. If a crash or takeover interrupts a failure receipt, exit alone is not clearance: keep the hold, reconcile the result and require a new scope decision if the failure count cannot be established or reached three. Apply the same explicit cleanup approval as for a host reservation. Never clear an unresolved hold to rerun the command.

A worktree mutation or unreadable disk audit after a command stops subsequent commands and counts as a failed check. Admission failures, including inability to create the marker, do not count as command failures. Another writer's edits during a denial are not attributed to DoD. After a successful worker receipt, recovery resumes verification of the reported revision, not a new worker. A failed final resource check leaves an already charged action prepared for retry.

If retry observations are unstable, `verification_unstable` retains the report. Stop competing edits before approving another observation. Only a stable revision mismatch invalidates the report. A repeatable `git diff --check` failure counts towards the three-failure limit. The supervisor records it with the worker receipt, even on the last budgeted turn, before another manager can take over.

`status --json` exposes the worktree marker as `verification_hold` independently of `waiting_reason` and task-specific `held_actions`. Plain status also shows the marker when another reason takes precedence.

## Host restart and OS service note

Chaldea never registers background daemons or OS services automatically. To survive terminal or host restarts on a single machine, invoke `chaldea-runtime resume --run-id <run_id> ...` manually or under a user-configured supervisor (`launchd`, `systemd --user`, or Windows Task Scheduler) pointing at the same external `--state-dir`. Each invocation acquires the next monotonic `owner_epoch`, reconciles any unknown actions, and advances only ready work within approved budgets.

## Verification and limits

- Unit tests: `cargo test --locked -p chaldea-runtime`
- Synthetic-repo experiments (after the formal build): `cargo run --locked -p chaldea-runtime --bin chaldea-experiments -- --mode subprocess-cli --stability-seconds 0.05`
- Formal proofs and fixtures: `cd formal && lake build && .lake/build/bin/chaldea-trace fixtures expected.json && .lake/build/bin/chaldea-trace --runtime fixtures/runtime expected-runtime.json`
- Not included: `codex app-server` transport, multi-host coordination, automatic Stage-3 PR merging, or automatic OS service installation.
