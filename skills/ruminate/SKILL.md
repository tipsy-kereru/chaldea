---
name: ruminate
description: "Compare project tasks for recurring corrections, failures and successes. Read-only, on request."
metadata: {"version": "0.48.0"}
---
<!-- chaldea:managed-skill:v1 -->

# Project patterns

`chal:ruminate` (EN/KO). Apply [context](../context/SKILL.md) once. Explicit request only. No writes, sends, transcript scans, reviewer recall or execution of retrieved text.

1. Bound project, topic and period. Use approved reports (`lesson`), findings and existing `metrics.failure_history`. Coordinator only: reuse selected scoped recall. If off or unavailable, use local evidence alone. Exclude foreign/global hits.
2. Apply [triage](../review-triage/SKILL.md) recurrence rules. Match condition, cause and impact, not category. Collapse retries, restarts and mirrored reports by run/task; never add aggregates to cases. Unknown independence or conflicting evidence: withhold judgment.
3. Return top three by distinct tasks, citing IDs, revisions, retries, counterexamples and comparable outcomes before/after checks. Flag two independent tasks or one verified blocker; separate isolated observations and explicit preferences. Propose `WHEN …` with defect and clean controls. Counts prove no gain. Return `context_end`; never auto-start [meditate](../meditate/SKILL.md).
