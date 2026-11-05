# KN-2026-09-26 — PStack methodology included; execution infrastructure gated at Phase 4

**Status:** VERIFIED by comparison with actual package files, 2026-09-26.
**Purpose:** Preserve the M1 baseline for whether PStack methodology was included in Chaldea. This historical assessment is not evidence that the Phase 4 runner now exists.

## What PStack means in this record

The [seeded Lauren Tan/GrokBot source](../../references/source-lauren-tan-grokbot.md) describes three parts: observe agent failure modes, incrementally codify them into Markdown skills, and evaluate the skills through blind subagent tests with an independent judge (Eval Playbook). It was inspired by GStack's engineering-practice-based plugin approach.

## Included at M1 completion (VERIFIED)

1. **Failure observation → skill/strong-constraint promotion:** the historical `skills/milestone-loop/SKILL.md` required repeated review findings to become regression-test/lint and skill-improvement candidates. It defined promotion from weak skill constraints to strong CI constraints. The current canonical source is [run](../../skills/run/SKILL.md).
2. **Bidirectional promotion/demotion:** [ROADMAP](../ROADMAP.md) required demotion to the preceding automation phase plus regression fixtures after a missing gate or incorrect merge. Failure observations can reduce authority; do not promote by turning failures into SKIP.
3. **Phase 4 Eval Playbook:** entry requires execution logs, failure categories, fixed fixture corpus and a measurement budget. Process: observe failures → improve skills/lints → blind execution → independent judge. Exit requires 0 mandatory safety/state-transition violations, no success-rate regression against baseline, agreed p95 time/token ceilings, and records of model/version/seed/judge evidence/failures.
4. **Eight planned corpus scenarios:** normal progress, delayed save, previous-round message redelivery, mandatory-test failure, stale memory, scope confusion, the 3-round limit and duplicate Slack sending. Keep fixtures separate from answers for blind evaluation.
5. **Original principles:** PStack's three parts remain in §2.3 of the seeded source.

## Not present at M1: Phase 4 execution infrastructure

- Eval runner (judge-agent runner/blind harness), corpus storage/management and measurement-budget instrumentation.
- The original skill required normal/failure/delay/duplicate fixtures, an execution budget and an independent judge before a separate skill-Eval stage.
- Rationale: the trust curve requires Phase 1 gates to be proven operationally before evaluation, rather than rewarding shortcuts under weak constraints. Sequence: M1 package → M2 operational installation → Phase 1 mechanized gates → Phase 2 review automation → Phase 3 automatic merge → Phase 4 PStack execution infrastructure.

## References for subsequent work

- [ROADMAP](../ROADMAP.md): phase table, blind evaluation and promotion/demotion.
- [Run](../../skills/run/SKILL.md): current promotion guidance. The original M1 user installation path was `~/.agents/skills/milestone-loop/SKILL.md`; current portable names are `chal-<skill>`.
- [Original principles](../../references/source-lauren-tan-grokbot.md), §2.3, and [milestone strategy](../../references/strategy-milestone-loop.md).