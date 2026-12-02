---
name: risk
description: "Conservatively assess actual change content, impact, and trust boundaries and record required human approval; neither author identity nor file extension establishes low risk or automatic merge authority."
metadata: {"version": "0.10.0"}
---
<!-- chaldea:managed-skill:v1 -->

# Content-based risk and human approval

Invocation: logical `chal:risk`; native `/chal:risk`; portable `chal-risk`. Accept English and Korean requests. Select the user's explicit response language, otherwise the current request's language; preserve machine fields and identifiers.

Read [context](../context/SKILL.md), reuse a valid same-task record or establish it once. Preserve actual caller/role/authority/task/dispatch/run/round. Queries, PR labels, and author claims are not approval. Read-only reviewers return assessments without changing source/configuration/shared memory/report files. This leaf creates no authority/project policy and does not reset run/round.

## Assessment procedure

1. Read actual diff, user impact, recoverability, trust boundaries, and project approval policy. Do not classify by author reputation or file extension. Markdown changing execution/authority instructions is sensitive. Without policy, the following are conservative review criteria, not a new automatic-approval policy.
2. Treat data loss/deletion, authentication/permissions/secrets/personal data/external transfer, installers/updaters, CI/runners/releases, skill/AGENTS/prompt authority, and public/production deployment as potentially high risk. Do not lower risk when impact scope, reproducibility/verifiability, or recovery paths are unclear.
3. Even bounded internal restructuring requires caller/behavior/runtime impact analysis. Wording/typo edits can change commands, paths, support scope, or authority. For low risk, identify exactly which behavior/boundaries remain unchanged and the evidence. Use actual project risk labels; if absent, mark high/medium/low as provisional with reasons.
4. Tabulate required approver roles, target actions (commit/push/PR/merge/install/deploy/external transfer), target identity, and conditions. Link actual approval text/ID, approver, and time; agent PASS cannot replace human approval. Reassess approval validity for affected scope after commit/base/dirty changes.
5. Connect mandatory Testing evidence, open findings, [ci-gate](../ci-gate/SKILL.md), and [recovery](../recovery/SKILL.md) readiness. Risk acceptance cannot waive unresolved blockers or unmet mandatory DoD. Approved deferral covers only nonblocking items permitted by existing DoD.

## Return

Record `change and impact / trust boundary / risk level and reason / evidence and uncertainty / required approver and action / actual approval and identity / remaining conditions` under Risk and `context_end` in the existing report/response. Low risk is **not automatic merge authority**. Do not introduce automatic merge, relax human approval, or configure merge queues/services without existing staged operational evidence and separate explicit approval. Return the gate result to the coordinator only.
