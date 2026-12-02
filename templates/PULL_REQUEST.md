## Why

<User goal, observable result and approved scope>

## Changes

<Behavior changes, caller migration and exclusions>

## Testing

| Command or exercised behavior | cwd/environment | Exit or observed result | Head/base/dirty identity | Evidence |
|---|---|---|---|---|
| <Actually executed action> | <Value> | <Value> | <Value> | <Path/ID> |

Not run, failed, missing required CI/human approval or unconfirmed native load: <actual status>. Local test success is not proof of functional execution or remote merge enforcement. Package files, native registration/discovery/invocation, external integration round trips and remote required checks need distinct evidence.

## Risk

<Impact, trust boundaries, conditional security-review result, required human approval, approver and target revision>

Low risk or AI PASS does not grant commit, push, deployment or merge authority.

## How to revert

<Observation signals, stop/recovery triggers, owner, recovery targets/method and recovery verification>

For installation/upgrades, include actual files, original-state backups, selected skill root and harness-loaded state. Reverting source alone does not restore an installed package. Do not downgrade or perform destructive rollback without explicit approval. Project state migration is bounded to approved `.caldea`/`.calidea` → `.chaldea` inputs; do not rewrite arbitrary user source or configuration.

## Promotions

<Per blocking or repeated finding: ladder rung (architecture/API, type, lint/static check, test, prose rule), `done`/`proposed`/`none`, evidence or reason. Lint messages name the root-cause fix. Out-of-scope checks are proposed follow-ups.>

## Review

<Reviewed head/base/dirty identity, round and round limit with its source, verdict, disposition evidence for each finding ID and unresolved items>

Final PASS must cover the same revision; the first review counts toward the round limit (three unless a trusted source sets 1–5). Human approval and required CI remain separate gates.

This is an optional Chaldea template. The installer does not overwrite a target project's PR template, REVIEW, CI or CODEOWNERS. English and Korean use are supported; the user's explicit language and format take precedence over this template's language.
