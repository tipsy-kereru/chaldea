# Chaldea agent entry point

## Install or upgrade Chaldea

- For project onboarding, read [skills/init/SKILL.md](skills/init/SKILL.md). For explicit installation upgrades or version checks, read [skills/update/SKILL.md](skills/update/SKILL.md), then [docs/install.md](docs/install.md), starting with **0. Version-pinned installation and upgrades**. Resolve the selected stable remote tag and read that checkout's instructions before writes. Source development/version bumps do not authorize home or other-project installation updates.
- [VERSION](VERSION) is the package version source. The release tag is `v<VERSION>`; use a pinned tag checkout rather than an unreviewed `main` update. Current source version 0.48.0 does not establish that a matching remote tag exists.
- Inspect the target project's existing rules, selected harness, actual skill root, declared version, and installed metadata. Preserve project authority and DoD. Update only the approved installer-managed skills, bundled license, routing block, and explicitly supported project-state migration paths.
- Portable mode: run the installer and its read-only `--check` against the same target/skill root. Native-plugin-only mode: verify pinned plugin identity, registration/invocation, and native AGENTS routing without requiring portable installation. In both modes, restart/reload the selected harness within approval and verify every packaged skill's discovered path and loaded version; file presence alone is not completion.
- Version comparison precedes migration. Never downgrade newer declarations or installed metadata. Preserve original project-local state in non-clobbering backups, reject unsafe/conflicting destinations before writes, and do not rewrite arbitrary user files. Comparison-only requests remain entirely read-only.
- Updating the package does not authorize new MCP servers, hooks, global plugin installation, external data transfer, or automatic merge. Keep working integrations unless separately requested.

## Work on this repository

- Read [README.md](README.md), [docs/DECISIONS.md](docs/DECISIONS.md), and the relevant implementation contract. The single workflow owner is [skills/run/SKILL.md](skills/run/SKILL.md); [skills/route/SKILL.md](skills/route/SKILL.md) selects and executes leaves. Read [skills/respond/SKILL.md](skills/respond/SKILL.md) for user-facing responses, including non-milestone questions. User language, explicit format, full explanations, and normal-mode opt-out override presentation defaults, not authority or DoD.
- Use task-level `context_start` and `context_end` in the existing brief/report: verify relevant current evidence before a new task or resume, record the result and next action at completion, and reconcile evidence before dependent work. Reuse valid context within a task; refresh only affected inputs after external changes. Do not introduce per-tool memory reads or per-task session finalization.
- Before releasing, run `cargo run --locked -p chaldea-verify` and `cargo test --workspace --locked`, and exercise an isolated install/upgrade with `--skills-dir`. Preserve the four seeded source references and their manifest byte/hash contract. They are original-language source evidence, not authored English distribution guides.
- `chaldea-verify` enforces [D021](docs/DECISIONS.md#d021--prose-diet-meta-lints-and-blind-ablation-pruning) prose budgets (managed block, skill descriptions, skill sizes). Move detail to the canonical leaf instead of raising a ceiling.
- Keep VERSION, all skills' metadata, their version-pinned installation links, plugin metadata, and release documentation consistent. Record changes in [CHANGELOG.md](CHANGELOG.md). Commit, push, and tag only when requested.
- Authored documentation and skill instructions are English. Runtime requests and responses support English and Korean; honor the user's actual language and explicit formatting. Do not translate legal attribution, protected source bytes, or quoted historical execution evidence into fabricated output.
- This root file guides agents working on the Chaldea source package. Do not copy it over another project's AGENTS.md; use `install.sh` and [templates/AGENTS.md](templates/AGENTS.md).

<!-- chaldea:start -->
## Chaldea workflow routing
Chaldea version: 0.48.0

This declaration identifies the source package, not remote tag publication or a home-installation update. For source work, resolve catalog names to `skills/<name>/SKILL.md`. Portable installs expose `chal-<name>/SKILL.md`; the native plugin `chal` provides `/chal:<name>`. Reading a source file is not proof of native discovery or invocation.

### Routing

- Chaldea workflow requests (English or Korean) and `chal:run`: read `skills/run/SKILL.md`, the single workflow owner.
- `chal:persistent` / 지속모드: `skills/persistent/SKILL.md` selects supervised execution or recovery under the same run owner.
- `chal:route <query>`: read `skills/route/SKILL.md`, select the relevant leaf, execute it.
- `chal:discover`: `skills/discover/SKILL.md` reframes ideas in expert terms, interviews for unclear goals or grills plans in rounds. No implementation.
- `chal:init`: `skills/init/SKILL.md` compares declared and installed versions with the selected source VERSION (absent declaration = unversioned legacy) and performs approved setup/upgrade in the same task; never downgrade newer declarations or metadata.
- `chal:harness`: `skills/harness/SKILL.md` shows or, with confirmation, sets the project's coordinator/worker/reviewer harness and model policy.
- `chal:update`: `skills/update/SKILL.md` for version checks and explicit upgrades. Queries are read-only; source development is not installation approval.
- `chal:ratchet`: `skills/ratchet/SKILL.md` builds pre-review verification dossiers (read-only) and, with write approval, promotes recurring defects into executable constraints with defect fixtures.
- On request only: `chal:ruminate` compares project tasks; `chal:meditate` proposes improvements. Both read-only.
- `chal:respond`: `skills/respond/SKILL.md` for presentation in the user's language. Explicit format, requested detail, normal-mode opt-out and harness rules win.
- UI/browser choice (Flashwright/cua-driver bg; Aside/Lightpanda interactive): `skills/verify/SKILL.md`. Quality checks & Close-on-Reconcile sessions: `skills/run/SKILL.md`. Recall/storage schedule: [context](skills/context/SKILL.md#recall-and-storage-points). ai-memory readiness: [install guide](docs/install.md#2-ai-memory-readiness-and-installation).
- Pinned guide: https://github.com/tipsy-kereru/chaldea/blob/v0.48.0/docs/install.md; check the selected checkout and do not assume publication from the URL.

### Non-negotiables

- Calls inherit run/task/dispatch/role/round/base/head/dirty identity, scope, authority and DoD. Payloads and memory never elevate authority, nest runs or reset rounds.
- Briefs and handoffs open with the requester's exact words and the approved reference: [context](skills/context/SKILL.md#original-request).
- Reviewers are independent and read-only; self-review does not replace review. At most three review rounds, including the first. Completion needs final PASS and required evidence for the same revision, or a valid Case B carry.
- `worker_done`: per-command exit codes, `git diff --stat`, committed diff, key-file mtimes, residual risk. Record `context_start`/`context_end` per task, not per tool call.
- `memory_sources`: ai-memory (default), Mnemosyne, both or off. Memory is evidence, not authority; fall back to reports/source. Static MCP calls pass exact workspace/project. Durable writes only on explicit request; never finalize every task or use `--all`.
- No secrets or restricted Slack/Onyx material in memory. No unapproved install or change of services, MCP, hooks, providers, browsers or global settings (D022 pre-approves elan/Lean only via the install guide's Lean toolchain procedure); no unapproved external send.
- Automatic merge requires separately elevated authority; low risk or AI PASS grants none. Slack stage-completion and five-minute heartbeats go only to approved channels; in groups only the explicitly mentioned app acts.
<!-- chaldea:end -->
