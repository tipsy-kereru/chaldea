# Optional single-host unattended orchestration runtime (Issue #9 / D032)

This document defines the responsibility split, code contracts, and operating rules for Chaldea's **optional** single-host unattended run manager (`runtime/chaldea_runtime/`). Like [`formal/`](../formal/README.md), it is an opt-in source component and is **not** installed or started automatically by [`install.sh`](../install.sh).

## Four-layer responsibility split

| Layer | Owner | Owns | Does NOT own |
|---|---|---|---|
| **1. Rules & workflow contract** | [`skills/run/SKILL.md`](../skills/run/SKILL.md), [`skills/recovery/SKILL.md`](../skills/recovery/SKILL.md), [`docs/workflow.md`](workflow.md), [`docs/DECISIONS.md`](DECISIONS.md) | 3-round review cap, same-revision three-party completion, independent read-only reviewer, authority boundaries, opt-in unattended contract, consolidated decision reporting | Process supervision, SQLite I/O, hardcoded harness CLI flags (D028), implicit authority grants |
| **2. Formal safety model** | [`formal/ChaldeaFormal/Run.lean`](../formal/ChaldeaFormal/Run.lean), [`formal/ChaldeaFormal/Runtime.lean`](../formal/ChaldeaFormal/Runtime.lean), [`formal/ChaldeaFormal/RuntimeTrace.lean`](../formal/ChaldeaFormal/RuntimeTrace.lean) | Machine-checked proofs of coordinator and unattended-runtime invariants (monotonic lease epoch, single-writer exclusion, receive-before-ACK atomicity, unknown-outcome hold, budget/cancel stop, permission isolation, Orca decoupling) and trace replay (`chaldea-trace`) | OS processes, disk I/O, CLI invocation |
| **3. Run manager core (code)** | `runtime/chaldea_runtime/` (`store.py`, `scheduler.py`, `decisions.py`, `disk_gate.py`, `process_fence.py`, `supervisor.py`, `trace_export.py`) | External SQLite WAL persistence outside the worktree, transactional receive+outbox commit before ACK, lease fencing (`owner_epoch`), single-target PID exit checks, 5s two-observation disk gate, D025 `allowed_paths` check, F3 failure signatures, budget/cancel enforcement, consolidated decision queue | Writing code or issuing review verdicts (LLM roles), auto-merging, editing global harness configs |
| **4. Harness adapters & Orca observer** | `runtime/chaldea_runtime/adapters/`, `runtime/chaldea_runtime/orca_bridge.py`, `runtime/chaldea_runtime/cli.py` | Pre-assignment read-only capability preflight, non-interactive `claude` / `codex` / `agy` invocation and session resume, role-scoped permission flags, outcome classification (`completed`, `permission_denied`, `rate_limit`, `unknown`), read-only Orca projection decoupled from run cancellation | Editing `~/.codex/`, `~/.claude/`, or `~/.gemini/antigravity-cli/settings.json`, auto-running `orca open` or `orca terminal switch` (D031), treating Orca window closure as cancellation |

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

## CLI quick reference

Run from `runtime/` (or with `PYTHONPATH=runtime`):

```bash
python3 -m chaldea_runtime preflight --worktree /abs/worktree --harness all --role worker
python3 -m chaldea_runtime --state-dir /abs/outside/state start --worktree /abs/worktree --spec /abs/tasks.json --budget-turns 6 --budget-usd 5.0
python3 -m chaldea_runtime --state-dir /abs/outside/state resume --run-id <run_id> --agents-md /abs/worktree/AGENTS.md
python3 -m chaldea_runtime --state-dir /abs/outside/state status --run-id <run_id> --json
python3 -m chaldea_runtime --state-dir /abs/outside/state decisions --run-id <run_id>
python3 -m chaldea_runtime --state-dir /abs/outside/state decide --run-id <run_id> --task-id 1 --approve --note "Granted"
python3 -m chaldea_runtime --state-dir /abs/outside/state cancel --run-id <run_id>
python3 -m chaldea_runtime --state-dir /abs/outside/state export-trace --run-id <run_id> --output /abs/trace.json
```

Replay any exported trace against the Lean 4 runtime model:

```bash
cd formal && .lake/build/bin/chaldea-trace --runtime-single /abs/trace.json
```

## Host restart and OS service note

Chaldea never registers background daemons or OS services automatically. To survive terminal or host restarts on a single machine, invoke `chaldea_runtime resume --run-id <run_id> ...` manually or under a user-configured supervisor (`launchd`, `systemd --user`, or Windows Task Scheduler) pointing at the same external `--state-dir`. Each invocation acquires the next monotonic `owner_epoch`, reconciles any unknown actions, and advances only ready work within approved budgets.

## Verification and limits

- Unit tests: `python3 -m unittest discover -s runtime/tests -v`
- Synthetic-repo experiments: `runtime/experiments/run_experiments.py`
- Formal proofs and fixtures: `cd formal && lake build && .lake/build/bin/chaldea-trace fixtures expected.json && .lake/build/bin/chaldea-trace --runtime fixtures/runtime expected-runtime.json`
- Not included in this first implementation: `codex app-server` transport (deferred), multi-host coordination, automatic Stage-3 PR merging, automatic OS service installation, and porting existing Python scripts (`install.sh`, `scripts/verify.py`, `scripts/test_install.py`) to Rust (deferred per D032).
