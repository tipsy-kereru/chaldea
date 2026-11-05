# ISSUE-CHALDEA-001 — Chaldea package: research and repository implementation (M1)

This is the English rendering of the original M1 assignment, not a new authorization to execute its historical commit or installation steps. Original paths, deliverable names and command formats below identify the 2026-09-26 baseline. Current source identity and permissions are recorded in [D012](DECISIONS.md#d012--chaldea-050-source-identity-and-bounded-migration).

**Role:** Research and implementation worker for this repository; perform both research and implementation.
**Model/payload:** gpt-6-astra, thinking high.
**Deliverable evidence:** Include `git diff --stat` and core-file mtimes (`stat -f '%Sm %N' <file>`) in the completion report. Under the three-party verification rule, self-report is a lead, not proof.

## Goal and product context

Build the distribution package repository at the original path `/Users/kereru/Development/caldea-workflow`, now branded **Chaldea**. The package provides an installable methodology for this complete loop in other projects:

```text
User instruction → milestone development → verification (machine-judged gates)
→ commit → PR review → improvement → re-verification → next milestone
→ Slack progress reports at appropriate points
```

Orchestrate multi-agent harnesses such as OMP and Codex through Orca. Within the loop, ai-memory provides session continuity and Mnemosyne provides codebase knowledge graphs; their roles remain distinct.

## Required reading before implementation

1. `references/source-lauren-tan-grokbot.md` — principles: trust curve, strong/weak constraints, verification skills, Feature Map, PStack skill operations and head-chef model.
2. `references/strategy-milestone-loop.md` — milestone-loop proposal: idea-to-stack mapping, phased plan and risks.
3. `references/strategy-memory-stack.md` — local ai-memory/Mnemosyne checkouts, wiring commands and harness-specific cautions.
4. `references/authority-memory-comparison.ko.md` — official comparison and role boundaries; authoritative, not subject to arbitrary reinterpretation.
5. Local checkout references for installation citations:
   - ai-memory: `/Users/kereru/Development/ai-memory/docs/{install.md,usage.md,mcp-install.md,managed-workstreams.md,support-matrix.md}`
   - Mnemosyne: `/Users/kereru/development/mnemosyne/{README.ko.md,MANUAL.ko.md}`, §3.8 agent integration.
6. Existing verification skills to incorporate/reference:
   - `/Users/kereru/.hermes/profiles/cto/skills/autonomous-ai-agents/orca-review-cycles/SKILL.md`
   - `/Users/kereru/.hermes/profiles/cto/skills/autonomous-ai-agents/orca-workspace-pitfalls/SKILL.md`
   - If an authoring specification is needed: `/Users/kereru/.hermes/profiles/cto/skills/software-development/hermes-agent-skill-authoring/SKILL.md`.

## Original deliverables and scope

1. `README.ko.md` — introduction, trust curve, strong/weak constraints and quick start. The current distribution entry point is [README.md](../README.md).
2. `docs/00-research.md` — research synthesis, design rationale and idea-to-component mapping.
3. `docs/ROADMAP.md` — four trust-curve phases: mechanized gates, automated review loops, automatic PR merge and skill Eval. Specify entry/exit conditions and completion judgments.
4. `docs/install.md` — instructions for an agent harness, not an integration-install script: ai-memory server/MCP/hooks for omp/codex/agy/claude, mandatory Codex/agy `finalize-session` rules, Mnemosyne pip/`add`/hooks/MCP/skill installation, Orca project registration, and checks such as `ai-memory status` and `mnemosyne config hook status`.
5. `docs/workflow.md` — milestone state machine from instruction through selection, development, verification gate, commit, PR, review cycle, improvement, re-verification and next milestone. Include transition conditions, the 3-round review limit, escalation, phase-completion/heartbeat Slack timing, and orca-cli `terminal create`, `orchestration dispatch/check` and worker_done contracts.
6. `templates/AGENTS.md` — authoring guide/template: explicit milestone DoD commands for typecheck/tests/build, commit format, required worker_done `git diff --stat` and mtime, and non-duplicative memory routing (ai-memory for session handoff; Mnemosyne for code-structure questions).
7. Historical `skills/milestone-loop/SKILL.md` — installable, frontmatter-bearing, self-contained full state-machine skill, incorporating/citing orca-review-cycles convergence and pitfalls verification standards. Its current canonical source is [run](../skills/run/SKILL.md).
8. `install.sh` — copy skills to `~/.agents/skills/` or `~/.claude/skills/`, insert a routing snippet into AGENTS.md with managed markers, preserve existing content, create timestamped backups and provide `--check`. The original marker was `<!-- caldea-workflow:start -->`; current marker/migration rules are in D012.

## Original implementation order

1. Read all six groups above.
2. Establish repository structure and write deliverables in order, starting with the original README.
3. Skill → template → install.sh → docs was also allowed; commit each completed file.
4. Historical commit format: `feat(caldea-m1): <Korean summary>` or `docs(caldea-m1):` for documentation only.
5. Perform self-verification and report completion.

## Completion criteria: machine-checkable DoD

- [ ] All 8 deliverables exist, each with at least 100 characters of substantive content.
- [ ] All relative links resolve, directly checked. D001 records the approved original-path boundary for seeded links.
- [ ] `install.sh` passes `bash -n`.
- [ ] The original milestone-loop skill has YAML frontmatter.
- [ ] Documents do not contradict references authority, especially memory-system role boundaries.
- [ ] Completion message includes `git diff --stat` and core-file mtimes.

## Constraints and provenance

- Never write secrets or API keys into files.
- Do not modify the four seeded files in references.
- Distinguish proposals from verified facts: PROPOSAL versus VERIFIED.
- The original assignment required Korean documents and unchanged code/commands. D012 now authorizes English authored distribution prose and bilingual use; that does not rewrite the original language requirement or historical outputs.
- Do not modify external repositories such as ai-memory or Mnemosyne; read them only.