# Changelog

## Unreleased

### Improvements

- Prefer installed, connected Aside and Lightpanda for browser work, subject to explicit user/harness/project browser requirements. Route user interaction, confirmation, visual checks and tasks that ordinary headless browsers cannot complete to Aside; prefer Lightpanda for lightweight non-visual headless automation, with evidence-based fallback to Aside, including its headless mode when appropriate.
- Distribute the guidance through the standalone milestone skill, managed AGENTS snippet, repository entry point, project template and workflow documentation. Preserve required verification and approval boundaries; do not automatically install browsers/MCP servers or transfer private sessions between tools.

## 0.3.0 - 2026-10-13

### Features

- Add `caldea-update` for explicit installation upgrades or read-only version checks. Resolve stable remote tags using numeric SemVer, pin the selected checkout, preserve the actual project/harness/skill root and follow the destination version's installation contract.
- Bundle and verify all three managed skills through the existing installer. Require post-install checks and actual loaded-version evidence, including self-updating the update skill; preserve unmanaged collisions, project authority and external integrations.

### Documentation

- Route Caldea update requests through the new skill and document latest-stable and exact-tag usage. Source development/release requests do not authorize home installation updates, automatic updates or downgrades.

## 0.2.0 - 2026-10-13

### Features

- Bundle a Korean Caldea-adapted `i-have-adhd` response skill from ayghri/i-have-adhd, pinned to revision `1ecea1993b7fce257ffbd686c070948b5e07eda6`, with its MIT license. Lead with actionable answers, number steps, make results visible and group long lists without hiding required evidence.
- Install and read-only check both managed skills and the response skill license. Preserve unmanaged skill collisions, project rules, backups, idempotency and preflight validation; no upstream plugin, hook or runtime download.

### Documentation

- Apply accessible response defaults through the installed AGENTS marker, milestone loop, project template and installation guidance, including non-milestone replies, user language/format overrides, full explanations and normal-mode opt-out.
- Preserve permissions, DoD, same-revision review and machine-readable reports. Require separate verification of both loaded skill versions rather than treating copied files as native harness activation.

## 0.1.2 - 2026-10-09

### Improvements

- Add task-level `context_start` and `context_end` to the existing brief/report. Verify relevant current evidence before new work, handoff or resume; reconcile the completion report before dependent work.
- Reuse valid context within a task and refresh only affected inputs after external changes. Record failed/blocked outcomes too; preserve read-only review, revision gates, memory scope and session lifecycle boundaries.
- Distribute the checkpoints through the self-contained skill, managed AGENTS routing, project template and workflow guide. No new hooks, memory backend, router or per-tool recall loop.

## 0.1.1 - 2026-10-08

### Fixes

- Correct pinned installation instructions for the private repository: use existing SSH access, document authenticated HTTPS as an alternative, and read the local checkout when an unauthenticated web reader cannot fetch the guide.
- Preserve published v0.1.0; do not rewrite its tag or change repository visibility or global authentication settings.

## 0.1.0 - 2026-10-08

First versioned release; earlier M1 work was untagged.

### Features

- Reinforce the existing milestone loop with validation-bar protection, conditional security threat checks and measured performance verification. Preserve Caldea's roles, authority, DoD, same-head PASS and three-round limit.
- Add a canonical VERSION, skill `metadata.version`, installer `--version` and version-pinned installation guidance in the managed project marker. Reject mixed package/skill versions before writes.

### Documentation

- Add AGENTS.md and CLAUDE.md discovery entry points for agent harnesses, with pinned-tag installation, upgrade, read-only checks and loaded-version verification.
- Document installation boundaries and the actual verification evidence. No external agent-skills plugin, router or hook is installed.
