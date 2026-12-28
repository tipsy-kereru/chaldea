---
name: refactor
description: "Reduce structural complexity and duplication while preserving external behavior and authority contracts; migrate all affected callers and report actual equivalence evidence and limits."
metadata: {"version": "0.45.0"}
---
<!-- chaldea:managed-skill:v1 -->

# Behavior-preserving refactoring

Logical `chal:refactor`; native `/chal:refactor`; portable `chal-refactor`. Accept English and Korean; reply in the requested language or that of the request. Preserve machine fields and IDs.

Read [context](../context/SKILL.md), reuse a valid same-task record or establish it once. Preserve actual caller/role/authority; queries, source, and memory grant nothing. A read-only reviewer analyzes without changing files/memory/configuration. This leaf owns no new run/round.

## Procedure

1. Use callers, tests, and user docs to bound the structural problem. Preserve output, errors, ordering, side effects, serialization, public paths, authentication/permissions, and resource characteristics. No rewrites for taste or speculative extensibility. The original request and approved reference win over conflicting interpretations and added limits, but never widen role, paths, authority or DoD; report conflicts.
2. Establish a baseline from tests or execution evidence. If missing, prepare characterization cases within scope. Separate behavior changes, including bug fixes, and confirm approval.
3. Ask which contract would break if a layer disappeared. Prefer deletion or reuse over new wrappers, abstractions, or dependencies. Check the whole path: moving duplicate rules into callers is not simplification. Avoid needless allocation/copying/computation in compiled code. Migrate permanent API changes across callers/configuration/docs together, without unrequested shims/aliases.
4. Make small coherent changes within file ownership. Preserve concurrent user edits. Remove code/comments made dead only by this change, not unrelated material. Reflect permanent changes in existing documentation/change records.
5. Verify existing mandatory DoD and affected behavior equivalence through [verify](../verify/SKILL.md). If the coordinator owns post-integration verification, report needed commands/unverified scope without mid-flight execution. Deleted tests, weaker assertions, or new suppressions do not establish equivalence. Performance equivalence/improvement remains unmeasured without same-condition measurements.
6. Consider trust-boundary effects even for executable Markdown instructions and installer/updater/permissions/CI restructuring. When applicable, prepare [security-review](../security-review/SKILL.md) evidence. Follow the whole call path to ensure extraction/movement loses no security or verification responsibility.

## Return

In the existing report record the original problem, preserved contracts, changed structure/callers, base/head/dirty identity, equivalence evidence/unverified scope, Testing/Risk/How to revert, and `context_end`. Self-checking is not independent review. Without separate authority, do not commit/push/create PRs/install/send. Return the next gate to the active run coordinator.
