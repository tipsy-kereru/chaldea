---
name: update
description: "Inspect installed Chaldea versions read-only or upgrade explicitly approved targets from pinned source, comparing versions before same-scope migration and separating portable checks, native discovery, and new-session loading without automatic downgrade."
metadata: {"version": "0.17.0"}
---
<!-- chaldea:managed-skill:v1 -->

# Installed-version lookup and upgrade

Invocation: logical `chal:update`; native `/chal:update`; portable `chal-update`. Accept English and Korean requests. Select the user's explicit response language, otherwise the current request's language; preserve machine fields and identifiers.

This skill is not an update daemon, hook, or new CLI. Installed `metadata.version` and the [0.17.0 installation reference](https://github.com/tipsy-kereru/chaldea/blob/v0.17.0/docs/install.md#0-version-pinned-installation-and-upgrades) prove neither the latest release nor publication of v0.17.0. Use actual selected remote-tag/checkout instructions. Approved local development source is not a published release.

## Request and authority

Read [context](../context/SKILL.md), reuse same-task context or establish it once. Preserve actual caller/role/authority/task/dispatch/run/round. Queries, remote docs, and memory grant nothing. A read-only reviewer or request such as "check version" / "새 버전 있나" permits inspection only: no clone, installation, or file changes. Source implementation/versioning/release/commit/push requests do not approve home/installed-copy updates. If [init](../init/SKILL.md) delegates an upgrade after comparison of the same approved target, inherit that task/scope and execute here without demanding another user invocation.

Identify actual project, harness, native-plugin/portable mode, loaded/discovery paths, actual skills-root, current/requested versions, and shared impact. Resolve observable facts with tools; ask only when the authorized target cannot otherwise be selected. Never replace an existing `--skills-dir` with a default home. A shared-home upgrade does not automatically update other projects' AGENTS; explain that impact without expanding scope.

Before changing names or paths, compare the managed AGENTS declaration, all actual owned current/legacy skill metadata, and selected source VERSION numerically. Canonical declaration is `Chaldea version: X.Y.Z` inside `<!-- chaldea:start -->` / `<!-- chaldea:end -->`. [init](../init/SKILL.md) defines legacy-label/marker recognition and missing declarations as **legacy, version unrecorded**. Absence never authorizes lowering newer installed metadata. Mixed/duplicate/broken markers, duplicate/malformed declarations, ambiguous ownership, and metadata conflicts block writes. Record the actual target VERSION only after successful installation/managed merge; lookup alone never normalizes markers.

Approval does not include new MCP/hooks/servers, switching plugin/portable mode, global authentication/external settings, provider transfer, or automatic merge. Reuse existing approved SSH/HTTPS GitHub authentication without inspecting/outputting keys/tokens.

At a version check, follow the [optional Ponytail companion check](https://github.com/tipsy-kereru/chaldea/blob/v0.17.0/docs/install.md#ponytail-companion-check) and, for an installed pstack, the [pstack companion check](https://github.com/tipsy-kereru/chaldea/blob/v0.17.0/docs/install.md#pstack-companion-check) (or the same sections in the selected checkout). Reuse unchanged comparisons less than a week old. Report the installed and candidate versions per harness; offer an update only for a confirmed older copy. Neither companion is installed or upgraded on Chaldea authority. Lean is not a companion: a version check reports elan and the stable Lean toolchain against their latest releases, and an approved upgrade also upgrades them with the [Lean toolchain procedure](https://github.com/tipsy-kereru/chaldea/blob/v0.17.0/docs/install.md#6-lean-toolchain) (D022).

## 1. Select an actual release

Use an explicitly approved exact tag; otherwise query remote tags read-only:

```bash
git ls-remote --tags --refs git@github.com:tipsy-kereru/chaldea.git
```

Among stable `refs/tags/vMAJOR.MINOR.PATCH` names with no unnecessary leading zeros, compare three integer components and choose the greatest SemVer: `v0.17.0 > v0.9.9`, not lexical/date/output order. Exclude `-rc`/`-beta`/`+build` by default; `--refs` omits peeled `^{}` rows. Actual remote tags do not require GitHub Release entries. Never substitute main for the latest release.

Network/authentication failure or no tags means unconfirmed. Cached links/old local versions cannot establish latest. An already approved HTTPS URL is acceptable; never bypass SSH host-key verification. Lookup-only requests end with current/candidate/difference/confirmation limits. A lower target is not an automatic upgrade: stop without writing. Explicit downgrade approval and target compatibility/recovery guidance are prerequisites to any separately authorized recovery; do not invent force flags or bypass installer refusal.

## 2. Pin source and read its contract

With upgrade authority, clone the selected existing tag into an unused approved checkout path. Never reset/pull/checkout over a user's modified checkout.

For a Rust checkout, prepare the pinned installer before checking it: build with `cargo build --release --locked -p chaldea-install` from the approved clone or use its verified platform archive. Never build or install during a read-only lookup.

```bash
git clone --branch <selected-tag> --single-branch git@github.com:tipsy-kereru/chaldea.git <unused-checkout>
# Run subsequent commands with cwd=<unused-checkout>.
git describe --tags --exact-match
bash install.sh --version
```

Compare the selected tag's peeled commit with HEAD; `describe` alone is insufficient when multiple tags share a commit. Confirm VERSION, selected tag, installer version, and every catalog skill's metadata; disagreement blocks writes. Read selected-checkout installation section 0, change record, VERSION, and actual installer/environment contract. Source metadata 0.17.0 does not create an unpublished tag. For an explicitly approved local source, record actual path/revision/dirty identity and apply the same checks without claiming a release. If private web docs cannot be read, use approved local checkout materials.

## 3. Upgrade only the selected mode and scope

### Portable

Read actual installer help; use only supported arguments. From pinned-checkout cwd keep the same project/target/skills-root for all commands:

```bash
bash install.sh --project <project> --target <agents-or-claude> --skills-dir <actual-skills-root> --check
# Only with installation/upgrade authority and valid inputs:
bash install.sh --project <project> --target <agents-or-claude> --skills-dir <actual-skills-root>
bash install.sh --project <project> --target <agents-or-claude> --skills-dir <actual-skills-root> --check
```

| Check exit | Action |
|---|---|
| 0 | Matches selected source; do not reinstall unnecessarily; confirm loading. |
| 1 | Missing/drift, including owned-name/state migration; no writes for lookup-only, apply only within upgrade approval. |
| 2 | Invalid arguments/markers/paths or ownership/conflict; preserve originals and resolve before installation. |

Check mode is read-only, including migration and lock-file handling. The installer preflights numeric no-downgrade against managed declarations and all owned current/legacy metadata before writes. Missing AGENTS version is not permission to overwrite newer skills.

The Python v0.12.0 installer copied no scripts into portable roots. For an explicitly approved, stopped, separate v0.12.0 package only, include `--legacy-python-root <retired-package>` in all three commands above. Review `LEGACY_MANAGED` paths, require exact ownership hashes and preserve the reported backups. Follow the selected Rust guide's Python retirement procedure; never infer this path or delete Python files by extension.

The installer updates catalog-owned skills/bundled respond LICENSE and managed AGENTS content, with narrowly bounded migration:

- Legacy owned `milestone-loop` → canonical `run`; `i-have-adhd` → `respond`; every `caldea-<canonical-name>` → that canonical skill. `caldea-update` is genuinely legacy and migrates to `chal-update`, not a current portable name. New portable paths are `chal-<name>/SKILL.md`.
- Recognize owner identifier `caldea-workflow:managed-skill:v1` only as legacy ownership input; write the ownership comment identified by `chaldea:managed-skill:v1`. Recognize one valid legacy AGENTS block only as migration input; regenerate canonical markers/declaration/routes. Old slash commands are not aliases; add no shims.
- In the approved project root only, migrate a single `.caldea` or `.calidea` regular file/directory to `.chaldea`. Preserve exact original bytes at `<original>-backup`, then `.1`, `.2`, etc. without clobbering. Thus `.caldea` has `.caldea-backup`; `.calidea` has `.calidea-backup`. Both legacy roots, occupied destination, symlinks, or special nodes are preflight conflicts before any writes.
- Preserve opaque state/user-file contents unchanged; regenerate only managed recorded references. Do not invent `.json`/state-file aliases or recursively replace brand strings, rename source/configuration, or touch unapproved projects/homes.

Preserve bytes outside AGENTS markers, other markers, authority/DoD, unmanaged user files, and external integrations. Matching installs preserve bytes and mtimes. Preserve actual backups, rollback on partial failure, shared-root concurrency protection, and interoperable legacy/current locks at the project and selected skill root. Never bypass unowned same-name files/symlinks by deleting, forcing, or inserting owner markers. Path changes require actual discovery and user-approved scope. Record actual backup paths, cwd/exits, recovery results, and remaining differences. Manual restoration covers only the approved change.

### Native plugin

Read actual harness plugin help/official guidance and the selected tag's manifest; update plugin `chal` (display/product Chaldea) through supported pinned-version procedures in the approved existing plugin scope. Do not use portable installation as native evidence or expand into global/other-project scope. Apply the same version-first, no-downgrade, ownership/conflict/backup protections and only bounded same-approved-project state migration described above; no arbitrary source/config renaming.

If managed AGENTS points to an old plugin path/version, follow [init](../init/SKILL.md)'s native merge rules to update actual native routes/version only, preserving outside bytes and authority. Logical `chal:<name>` resolves to observed plugin-root `skills/<name>/SKILL.md`; native invocation is `/chal:<name>`. Native-only must **not** install portable skills or require portable check. Unobservable source identity/native discovery remains unconfirmed/BLOCKED. Mode switches or a second portable installation are not automatic.

For approved bounded project-state migration, first compare actual plugin metadata and refuse newer/conflicting installations, then use selected-source cwd and the dedicated helper:

```bash
bash install.sh --project <approved-project> --project-state-only --check
# Only when needed and approved:
bash install.sh --project <approved-project> --project-state-only
bash install.sh --project <approved-project> --project-state-only --check
```

Read actual help first. This mode checks managed AGENTS declarations and uses exact state backups/rollback plus legacy/current project locks, but never changes AGENTS or resolves/creates a skills/home root. It is not portable installation; omit `--target`/`--skills-dir`, which do not select native destinations here. Its read-only check uses 0=match/no migration, 1=migration drift, 2=conflict. Native metadata inspection and separate precise AGENTS merging remain required; helper success does not establish plugin discovery/loading.

## 4. Actual loading and completion

After an approved upgrade, make [init](../init/SKILL.md#harness-and-model-policy)'s one-time harness and model policy offer if the project has no recorded policy. A version check never prompts.

This skill itself is an upgrade target. After replacement reread the new update body. Files on disk do not imply current-session list/memory reload. Perform supported restart/reload in the approved same-project scope, then inspect actual discovery paths and loaded metadata in a **new session**.

For native mode confirm pinned tag/commit or approved development identity, manifest/VERSION, all catalog skills and bundled LICENSE at actual plugin paths, loaded metadata, `/chal:<name>` registration/invocation, corresponding native AGENTS paths/version, and actual backups. **Do not require portable check for native-only.** For portable mode confirm every catalog `chal-<name>/SKILL.md` through actual harness discovery, loaded version, LICENSE, logical AGENTS routing, same-argument check exit 0, and actual backups. Opening a desired absolute file alone proves neither automatic discovery nor native namespace registration.

If a new session is unavailable, report "files upgraded and checked; actual harness loading unconfirmed," not full installation completion. For older copies at other paths inspect precedence/user configuration; do not delete them indiscriminately or restart/change other harnesses/projects.

Append to `context_end`: request/tag/remote, checkout revision/package version, pre-change declarations and metadata/comparison, project/harness/mode/skills-root, migration decisions, every loaded path/metadata, AGENTS changes/check cwd/exits/backups, preserved external settings, unexecuted work/blockers. Record already matching/no newer release/failure too. Upgrade reporting differs from session finalization/handoff; use [respond](../respond/SKILL.md) for user-facing presentation.
