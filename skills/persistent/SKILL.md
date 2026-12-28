---
name: persistent
description: "Request persistent execution through chal:run, inspect status, stop or recover the same Rust workflow."
metadata: {"version": "0.45.0"}
---
<!-- chaldea:managed-skill:v1 -->

# Persistent execution

Logical `chal:persistent`; native `/chal:persistent`; portable `chal-persistent`. Accept English and Korean; reply in the requested or caller's language. Apply [context](../context/SKILL.md) once. Keep role, task/dispatch/run/round, scope and DoD. Workers and managed turns return to their coordinator; reviewers only inspect. Never nest runs.

**Execute** (“keep running after I disconnect”, “연결이 끊겨도 계속 실행해”): use the existing [chal:run](../run/SKILL.md) coordinator or enter it once with top-level authority. Require its Rust `workflow` handoff. This requests persistence, not permission to spend, send data, install or bypass gates. Missing authority, trusted matching runtime or enforceable limits means BLOCKED, never silent interactive fallback. Questions and status never launch work.

**Existing workflow:** match the trusted host receipt to the worktree, key, run ID and private state directory. Verify the trusted absolute `chaldea-runtime` path and matching `--version`; prefix controls with that path and `--state-dir STATE`. Block ambiguous targets.

- Status: `status --run-id ID --no-orca-probe --json` and `decisions --run-id ID --json`. Report progress, limits, holds and pending decisions; never approve by inference. For strict no-write access use existing reports only (SQLite may touch sidecars); flag stale evidence.
- `worker_timeout` decisions preserve edits in place. Check exit, external effects, unreported spend and the exact revision. Only explicit approval with a reconciliation note permits a fresh worker within remaining budgets; never approve an uncertain send.
- Stop only on explicit authorization: `cancel --run-id ID`, then check status and reconcile outstanding processes. Cancellation prevents new turns, not prior effects; closing Orca is not cancellation.
- Recover only through the authorized coordinator: repeat the original `handoff --worktree ROOT --key KEY` (no state override) or unregistered `workflow` with `--resume-only`, identical plan bytes, policy, Git identity, settings and auth flags. If the receipt was lost, reconcile only from the exact trusted launch request. Never use manual `start` or `resume`, reset budgets or resend uncertain work. Hold unconfirmed exits.

Record the receipt, actual status, report path and remaining gates in `context_end`. A detached launch guarantees neither survival nor PASS.
