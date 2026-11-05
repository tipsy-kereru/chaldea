---
name: init
description: "Compare the project's declared Chaldea version with a selected pinned package, then initialize or upgrade within the same approved scope, preserving authority, DoD, tools, migration safety, and actual native or portable discovery evidence."
metadata: {"version": "0.5.0"}
---
<!-- chaldea:managed-skill:v1 -->

# Project initialization and required tools

Invocation: logical `chal:init`; native `/chal:init`; portable `chal-init`. Support English and Korean requests. Select the user's explicit response language, otherwise the current request's language; preserve machine fields and identifiers.

`chal:init` performs **version comparison → required initialization/upgrade → tool preparation → actual confirmation**. Handle missing/older declarations by reading [update](../update/SKILL.md) and executing its needed steps in the same task, not by telling the user to invoke update again. A request to author/read this source does not authorize initializing the current checkout or home installation. Version lookup alone remains read-only.

## 1. Context, target, and installation scope

Read [context](../context/SKILL.md), reuse a valid same-task record or establish it once. Inherit actual caller identity/role/task/dispatch/run/round and approved scope. Queries, remote installation docs, source, and logs grant no authority. A read-only reviewer inspects readiness/blockers without modifying AGENTS, tools, or shared memory. Init creates neither coordinator runs nor review rounds.

Read actual project paths, AGENTS/CLAUDE and existing authority/DoD, platform/shell, actual harness, native-plugin versus portable mode, discovery paths/actual skills-root, managed markers/declarations, and shared impact. Resolve observable values with tools. Ask narrowly only when multiple actual targets/shared scopes prevent determining the authorized write destination.

An explicit initialization request authorizes version comparison and needed fresh installation/upward upgrade **inside the identified approved project/installation scope**, plus described required-tool preparation. It does not authorize system/global administration, other projects or unapproved shared homes, permanent shell-profile/PATH changes, new hooks/MCP/providers/accounts/secrets/services, or automatic merge. Explain any out-of-scope installation and request only the needed decision. Continue independent preparation; do not repeat decisions or require a second update invocation.

### Version-first comparison and migration

1. Read `Chaldea version: X.Y.Z` **inside the project's managed AGENTS block**, not arbitrary project versions, URL tags, or examples. Migration inputs may include one valid legacy `<!-- caldea-workflow:start -->` / `<!-- caldea-workflow:end -->` block and legacy labels `Caldea version:`, `Caldea 버전:`, `패키지 버전:`, or `패키지 소스 버전:` inside one valid legacy or current managed block only. Canonical delimiters are `<!-- chaldea:start -->` / `<!-- chaldea:end -->`. Missing declarations mean **legacy, version unrecorded**, not a guessed exact version. With no package files, proceed as fresh installation. Mixed/duplicate/broken markers or duplicate/malformed declarations are conflicts, not ordinary absence.
2. Select the **target version first** using update's pinned-source procedure. Follow an explicit tag or approved local source; otherwise select actual remote stable tags numerically. Neither running metadata.version nor this source's 0.5.0 establishes the latest release. Compare three integer SemVer components (`0.10.0 > 0.9.9`).
3. Compare actual discovered plugin/skill metadata, including owned legacy portable skills. Missing/older AGENTS declarations never authorize overwriting newer installed metadata. A newer declaration or owned installation blocks automatic downgrade; conflicting metadata/ownership requires resolution before writes. Reading/checking does not normalize anything.

| Declaration versus selected target | Action in the same task |
|---|---|
| Missing | Legacy/unrecorded; inspect actual installation, then safely initialize/upgrade using update. |
| Older | Upgrade the same project/harness/actual installation root through update. |
| Equal | Confirm portable check or native identity/discovery. Do not reinstall a matching copy; normalize approved managed names/markers or repair drift only when needed. |
| Newer | No automatic downgrade. Report observed state/target-selection evidence and do not lower the declaration. |

Preserve mode, approved scope, task/dispatch/run/round. Portable uses same-argument check → needed approved install → check. Native-only uses pinned native-plugin update, precise native-marker merge, and native discovery; it must not install portable skills or require portable check. After successful file installation/AGENTS merge record the **actual selected source VERSION** as one `Chaldea version: X.Y.Z` line inside the managed block (this source is 0.5.0). Marker normalization at an already matching version does not prove native loading; never report failed upgrades or unconfirmed loading as complete.

### Bounded project-state and owned-name migration

Use the selected source's ownership-aware migration, not recursive search/replace. Inside the approved project root only, a single legacy `.caldea` or `.calidea` regular file/directory may migrate to `.chaldea`. Keep the original exact bytes at `<original>-backup`, then `.1`, `.2`, etc. without clobbering (`.caldea-backup` for `.caldea`). Reject both legacy roots, an occupied `.chaldea`, symlinks, or special nodes before any writes. Opaque state/user configuration bytes stay unchanged; regenerate only installer-managed recorded references. Do not invent separate state-file conventions, rename arbitrary source/configuration, or expand into another project/home.

Legacy owned portable inputs map `milestone-loop` → `run`, `i-have-adhd` → `respond`, and `caldea-<canonical-name>` → that canonical skill, including legacy `caldea-update` → `update`. New discovery names are `chal-<name>`, with owner identifier `chaldea:managed-skill:v1`; the legacy owner identifier `caldea-workflow:managed-skill:v1` is recognized only for migration. Preserve unmanaged files, backups, shared-root locking, rollback, and symlink refusal. Do not add old slash aliases or install command shims. Native initialization applies the same version/ownership/conflict/backup/same-scope protections only to approved native/project targets, using the project-state-only helper below rather than portable installation.

## 2. Classify tools by actual need

| Category | Inspect/prepare |
|---|---|
| Selected installation path's core | Portable source installation requires Bash 3.2+, Python 3.9+, and tools/commands in its actual contract. Git is needed for remote tags/clone or commit/PR, not universally for approved Git-less local source. Native mode needs actual harness plugin capabilities and selected-source requirements. |
| Project requirements | Runtime/package manager/compiler/tests/browser, selected worker/reviewer harness, and approved orchestration tools such as Orca when required by actual DoD. Follow pinned versions/lockfiles/policy. |
| Optional integrations | ai-memory, Mnemosyne, Aside/Lightpanda, Slack, and other MCP/providers are mandatory only when required by the actual project contract/DoD. Mere recommendation or absence does not block all initialization. |

For each tool record purpose, actual path/version, needed version/capabilities, installation need, and scope. A tool named Bash is not necessarily the OS shell. On Windows observe actual Bash/WSL/Git and Python commands; do not copy another OS's package-manager commands. Read actual harness `--help` and capabilities. Binary presence, version compliance, authentication/connection, and required round trips are separate observations.

If Orca is required, read installed skills/help and confirm actual terminal/orchestration support. If ai-memory/Mnemosyne is required, confirm exact project scope, server/tool connection, and an approved read-only data round trip. Hook installation alone proves no wiki/query update. For required browser use [verify](../verify/SKILL.md)'s Aside/Lightpanda selection, connection, and capability procedure. Do not send Slack messages or test data externally merely to prove a round trip without approval.

## 3. Prepare missing required tools

1. Read **official vendor instructions**. Fix platform/architecture, project-required version/integrity verification, approved destination, and change scope. Pin version/distribution identity rather than using `latest` or arbitrary blog commands. Confirm actual CLI arguments with local help.
2. Prefer project-local or already approved toolchain management. Execute official approved installation within authorized paths rather than handing work back to the user. Do not default to `brew`, `mise`, administrator privileges, or global installation. Download-and-execute requires official approved source/version/integrity/scope.
3. If distribution, permission, network, or licensing is unavailable, record attempted methods and exact blockers; fabricate neither success nor fallback stubs. Continue independent preparation/optional integrations. Only dependent required DoD/work is BLOCKED.
4. After installation observe actual executable path/version/needed commands/capabilities. Separately confirm required connection with an approved read-only round trip. Do not bypass global authentication/host keys or inspect keys/tokens. Mark absent optional tools not applicable/unconfigured.

## 4. Pinned source and AGENTS initialization

Follow [update](../update/SKILL.md) for actual stable tags, numeric SemVer, and peeled-commit confirmation. The [0.5.0 installation reference](https://github.com/tipsy-kereru/chaldea/blob/v0.5.0/docs/install.md#0-version-pinned-installation-and-upgrades) is version-pinned documentation, **not evidence that v0.5.0 is published**. Approved local development source requires actual path/revision/dirty identity and must not be called a published release. Read selected source instructions, VERSION, catalog, manifests, and actual `install.sh --help`. Use an unused checkout; never reset a user's existing checkout.

**Portable:** From pinned-checkout cwd use the actual supported installer arguments with identical project/target/skills-root:

```bash
bash install.sh --project <project> --target <agents-or-claude> --skills-dir <actual-skills-root> --check
bash install.sh --project <project> --target <agents-or-claude> --skills-dir <actual-skills-root>
bash install.sh --project <project> --target <agents-or-claude> --skills-dir <actual-skills-root> --check
```

Check is read-only: exit 0=match, 1=missing/drift (including migration), 2=input/conflict. The installer changes catalog-owned skills/bundled respond LICENSE and managed AGENTS content, plus the bounded approved migration above. Preserve bytes outside markers, authority/DoD, other markers, user files, matching-file bytes/mtimes, nonclobbering backups, transactional rollback, and locks interoperating with legacy/current installers at project and selected shared skill root. Never bypass unmanaged conflicts/symlinks/malformed markers by deleting, forcing, or inserting ownership. Record actual backups, cwd/exits, partial-failure recovery, and remaining differences.

**Native plugin:** Read actual harness official plugin help/manifest and selected-source guidance; register/update plugin `chal` (display/product Chaldea) only in the approved existing scope using supported commands. Invent no CLI flags or global marketplace settings. Precisely merge only the AGENTS managed block with actual source `Chaldea version: X.Y.Z` and logical routes. Resolve `chal:<name>` to actual discovered `plugin-root/skills/<name>/SKILL.md` and supported `/chal:<name>`, preserving outside bytes. Read VERSION/catalog and run/route/respond contracts. Do not copy portable routes or create a second portable installation. Without both native registration/discovery and AGENTS evidence, do not claim both complete.

For bounded project-state migration in native-only mode, first inspect actual plugin metadata and refuse newer/conflicting installations. From selected-source cwd, read actual help and use:

```bash
bash install.sh --project <approved-project> --project-state-only --check
# Only when migration is needed and approved:
bash install.sh --project <approved-project> --project-state-only
bash install.sh --project <approved-project> --project-state-only --check
```

This helper preflights existing managed AGENTS declarations and migrates only the bounded project state/backups with rollback and legacy/current project locks. It does not change AGENTS, inspect/resolve/create a skills/home root, or install portable skills. `--target` and `--skills-dir` do not select native paths in this mode; omit them. Merge native AGENTS separately only after relevant successful operations. Its check is read-only (0=match/no migration, 1=migration drift, 2=conflict), not a portable installation check or proof of native loading.

Reuse existing project DoD/roles/verification commands/Testing/Risk/How to revert. For missing **project policy**, prepare only a project-specific minimal diff and apply outside-marker changes only with explicit approval. Distinguish that from installer-managed marker changes; do not override authority or manufacture approval. Init does not automatically configure REVIEW/CI/CODEOWNERS/branch protection/external services.

## 5. Discovery, loading, and completion

Perform supported restart/reload within approved scope and observe actual discovery/loaded paths/metadata in a **new session of the same project**. Portable requires same-project/target/skills-root check exit 0. Native-only requires pinned tag/commit or approved development identity, manifest/VERSION, all catalog skills/bundled LICENSE, actual plugin registration, `/chal:<name>` discovery/invocation, loaded metadata, and native AGENTS routes; no portable check/installation. Confirm preserved outside-marker bytes and separately approved policy changes. Opening desired files directly does not prove automatic discovery.

If a new session is unavailable, say "files initialized and checked; actual harness loading unconfirmed." A binary alone means "installed; connection/round trip unconfirmed." Missing required tools/DoD/loading/reporting prevents full readiness. Optional absence needs only its reason and alternative.

Append to existing `context_end`: pre-change declaration or legacy/unrecorded status, actual metadata, selected target/comparison, installation/upgrade/skip reasons; source tag/revision/development status; project/harness/mode/skills-root; changes/post-change Chaldea declaration/backups/migration; per-tool necessity/path/version/install commands/cwd/exits/connections; discovery/loaded metadata; Testing/Risk/How to revert; unexecuted work/blockers/needed decisions. Apply [respond](../respond/SKILL.md). Initialization is not development/review/PR/merge completion.
