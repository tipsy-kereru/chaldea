# KN-2026-09-26 — Multi-harness memory sharing and handoff through Orca

**Status:** VERIFIED (principles) + PROPOSAL (scenario procedures), 2026-09-26.
**Scope:** Session-preserving handoff among codex, OMP, Claude Code, agy and other harnesses in one Orca project. Based on degaza-v2 measurements: doctor reported codex 16/16 and omp 6/6 captured. These measurements do not prove every proposed scenario below.

## 1. Why memory survives a harness change

- **The ai-memory server owns memory, not the harness.** Harnesses connect to the same server (default 127.0.0.1:49374) through MCP/hooks. Memory keys use `(workspace_id, project_id, path)`; cwd and `.ai-memory.toml` determine scope, not which harness wrote it.
- **Disk is authoritative, not memory.** Orca evidence, commits and CI establish task state. ai-memory supplies recovery/handoff leads; see the [operating manual](../workflow.md).
- **Separate roles:** ai-memory for session handoff/prior decisions; Mnemosyne for current code structure/call relationships; Orca for command/task distribution. Do not ask both memory systems the same question.

## 2. Harness capture differences

See the [installation guide](../install.md) for version-specific prerequisites.

| Harness | MCP | Lifecycle hooks | Session-end rule |
|---|---|---|---|
| Codex | Available | Available | After the last turn, confirm `finalize-session --agent codex --session-id <exact-id>`. If already ended natively, record end/handoff evidence. |
| OMP | Available (full) | TypeScript extension hooks | Hooks capture session boundaries; no separate finalize obligation. |
| agy (antigravity-cli) | Available | Available; invocation 0 only for start boundary | Same finalize rule as Codex. |
| Claude Code | Available | Available | For concurrent sessions, server `[auto_scope] mode="per_session"` plus `--session-aware` bridge. |

Shared prerequisite: a project-root `.ai-memory.toml` marker enables event-stage capture. The installation field note records silent non-capture without it.

## 3. Transition scenarios

### A. Normal handoff from harness A to B, such as codex → omp

1. Ask A to write a handoff with current checkpoint, next action and remaining risks.
2. For Codex/agy, execute/confirm `finalize-session --agent <harness> --session-id <exact-id>`, including summary/handoff creation. OMP uses its automatic session boundary.
3. Start B in the same project directory, ask it to read the previous handoff and continue, then list/accept the handoff (claim-once; consume once).
4. With static MCP, provide exact `workspace`/`project` arguments on project-scoped calls. Do not guess folder-derived scope or rely on the last active project.

### B. Two harnesses in parallel

- Concurrent writers on one workstream cause lease conflicts. Use role-specific names, such as `codex-impl` and `omp-reviewer`; resume with `--workstream <name>`.
- Share at page level. Record implementation through commits/PR evidence and progress through each harness's handoff/pages.
- Sequence collision-prone changes through Orca orchestration tasks. Memory does not grant authority or coordinate work.

### C. Crash or forced termination

1. If termination preceded finalize, use `ai-memory backfill` to ingest local harness sessions (repeat execution is a no-op), then `ai-memory doctor` to check capture.
2. Recover the last valid commit, dirty diff, unfinished tasks and review round from source/logs. Compare memory handoff with actual source; do not repeat completed commands, commits or PRs.
3. Record recovery in a new handoff so the next harness need not repeat assumptions.

## 4. Orca integration

```bash
# Use different workstream names to avoid lease conflicts.
orca terminal create --worktree id:<repo-id>::<absolute-path> \
  --title M1-worker --command 'ai-memory run --new M1-worker codex' --json
orca terminal create --worktree id:<repo-id>::<absolute-path> \
  --title M1-reviewer --command 'ai-memory run --new M1-reviewer omp' --json
```

- `ai-memory run` wraps a managed workstream (lease, ledger, resume). Continue the same stream with `--workstream <name>`.
- Codex desktop GUI history uses the same local session store and can be ingested/checked through backfill/doctor. GUI and CLI harnesses read the same project memory.
- Orca task-create/dispatch is the command channel; ai-memory is the memory channel. Keep worker_done/dispatch receipts as Orca evidence and handoff content in ai-memory.

## 5. Acceptance evidence for transition and sharing

- `ai-memory doctor` shows capture for every recently used project harness.
- After switching, an actual recall in the new harness confirms handoff receipt; static MCP calls include workspace/project.
- Compare memory against `git log` and `git status`. If they disagree, disk evidence takes precedence.