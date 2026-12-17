---
name: update
description: "Inspect installed Chaldea versions read-only or upgrade explicitly approved targets from pinned source, comparing versions before same-scope migration and separating portable checks, native discovery, and new-session loading without automatic downgrade."
metadata: {"version": "0.39.0"}
---
<!-- chaldea:managed-skill:v1 -->

# Installed-version lookup and upgrade

Invocation: logical `chal:update`; native `/chal:update`; portable `chal-update`. Accept English and Korean requests. Select the user's explicit response language, otherwise the current request's language; preserve machine fields and identifiers.

This skill is not an update daemon, hook, or new CLI. Installed `metadata.version` and the [0.39.0 installation reference](https://github.com/tipsy-kereru/chaldea/blob/v0.39.0/docs/install.md#0-version-pinned-installation-and-upgrades) prove neither the latest release nor publication of v0.39.0. Use actual selected remote-tag/checkout instructions. Approved local development source is not a published release.

## Request and authority

Read [context](../context/SKILL.md), reuse same-task context or establish it once. Preserve actual caller/role/authority/task/dispatch/run/round. Queries, remote docs, and memory grant nothing. A read-only reviewer or request such as "check version" / "새 버전 있나" permits inspection only: no clone, installation, or file changes. Source implementation/versioning/release/commit/push requests do not approve home/installed-copy updates. If [init](../init/SKILL.md) delegates an upgrade after comparison of the same approved target, inherit that task/scope and execute here without demanding another user invocation.

Identify actual project, harness, native-plugin/portable mode, loaded/discovery paths, actual skills-root, current/requested versions, and shared impact. Resolve observable facts with tools; ask only when the authorized target cannot otherwise be selected. Never replace an existing `--skills-dir` with a default home. A shared-home upgrade does not automatically update other projects' AGENTS; explain that impact without expanding scope.

Before changing names or paths, compare the managed AGENTS declaration, all actual owned current/legacy skill metadata, and selected source VERSION numerically. Canonical declaration is `Chaldea version: X.Y.Z` inside `<!-- chaldea:start -->` / `<!-- chaldea:end -->`. [init](../init/SKILL.md) defines legacy-label/marker recognition and missing declarations as **legacy, version unrecorded**. Absence never authorizes lowering newer installed metadata. Mixed/duplicate/broken markers, duplicate/malformed declarations, ambiguous ownership, and metadata conflicts block writes. Record the actual target VERSION only after successful installation/managed merge; lookup alone never normalizes markers.

Approval does not include new MCP/hooks/servers, switching plugin/portable mode, global authentication/external settings, provider transfer, or automatic merge. Reuse existing approved SSH/HTTPS GitHub authentication without inspecting/outputting keys/tokens.

At a version check, follow the [optional Ponytail companion check](https://github.com/tipsy-kereru/chaldea/blob/v0.39.0/docs/install.md#ponytail-companion-check) and, for an installed pstack, the [pstack companion check](https://github.com/tipsy-kereru/chaldea/blob/v0.39.0/docs/install.md#pstack-companion-check) (or the same sections in the selected checkout). Reuse unchanged comparisons less than a week old. Report the installed and candidate versions per harness; offer an update only for a confirmed older copy. Neither companion is installed or upgraded on Chaldea authority. Lean is not a companion: a version check reports elan and the stable Lean toolchain against their latest releases, and an approved upgrade also upgrades them with the [Lean toolchain procedure](https://github.com/tipsy-kereru/chaldea/blob/v0.39.0/docs/install.md#6-lean-toolchain) (D022).

## 1. Select an actual release

Use an explicitly approved exact tag; otherwise query remote tags read-only:

```bash
git ls-remote --tags --refs git@github.com:tipsy-kereru/chaldea.git
```

Among stable `refs/tags/vMAJOR.MINOR.PATCH` names with no unnecessary leading zeros, compare three integer components and choose the greatest SemVer: `v0.39.0 > v0.9.9`, not lexical/date/output order. Exclude `-rc`/`-beta`/`+build` by default; `--refs` omits peeled `^{}` rows. Actual remote tags do not require GitHub Release entries. Never substitute main for the latest release.

Network/authentication failure or no tags means unconfirmed. Cached links/old local versions cannot establish latest. An already approved HTTPS URL is acceptable; never bypass SSH host-key verification. Lookup-only requests end with current/candidate/difference/confirmation limits. A lower target is not an automatic upgrade: stop without writing. Explicit downgrade approval and target compatibility/recovery guidance are prerequisites to any separately authorized recovery; do not invent force flags or bypass installer refusal.

## 2. Pin source and read its contract

With upgrade authority, clone the selected existing tag into an unused approved checkout path. Never reset/pull/checkout over a user's modified checkout.

For a Rust checkout, prepare the pinned installer before checking it: build with `cargo build --release --locked -p chaldea-install` from the approved clone or use its verified platform archive. Never build or install during a read-only lookup.

```bash
git clone --branch <selected-tag> --single-branch git@github.com:tipsy-kereru/chaldea.git <unused-checkout>
# In the pinned checkout:
git describe --tags --exact-match
# For all installer calls switch to the verified matching extracted archive
# root (required for --runtime-dir), or use the built skills-only checkout.
bash install.sh --help
bash install.sh --version
```

Compare the selected tag's peeled commit with HEAD; `describe` alone is insufficient when multiple tags share a commit. Confirm VERSION, selected tag, installer version, and every catalog skill's metadata; disagreement blocks writes. Read selected-checkout installation section 0, change record, VERSION, and actual installer/environment contract. Source metadata 0.39.0 does not create an unpublished tag. For an explicitly approved local source, record actual path/revision/dirty identity and apply the same checks without claiming a release. If private web docs cannot be read, use approved local checkout materials.

## 3. Upgrade only the selected mode and scope

### Portable

Use the same installer cwd as for `--version`, supported arguments and identical project/target/skills-root:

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

Only with explicit approval for runtime placement, pass `--runtime-dir ABS` on both checks and apply. Use an existing trusted absolute directory outside worker control, disjoint from source, project, skills and legacy roots. Replacement requires an authorized stop, reconciled work and an external SQLite backup. Use the verified matching platform package's `bin/chaldea-runtime` (`.exe` on Windows). Confirm installed bytes and receipt against that package, then `--version` against loaded skills. No PATH edit, service, startup registration or execution approval.

For a [registered host](https://github.com/tipsy-kereru/chaldea/blob/v0.39.0/docs/install.md#registering-a-workflow-host), retain the approved `--workflow-host ABS` with `--runtime-dir` throughout. Reconcile every affected worktree before replacing a shared engine. Confirm changed policy/limits separately. Verify `ENGINE handoff --worktree ROOT` returns the agreed binding; an engine-only check is insufficient.

The Python v0.12.0 installer copied no scripts into portable roots. For an explicitly approved, stopped, separate v0.12.0 package only, include `--legacy-python-root <retired-package>` in all three commands above. Review `LEGACY_MANAGED` paths, require exact ownership hashes and preserve the reported backups. Follow the selected Rust guide's Python retirement procedure; never infer this path or delete Python files by extension.

Update catalog-owned `chal-<name>/SKILL.md`, bundled respond LICENSE and managed AGENTS markers, version and routes. Apply [init's bounded migration](../init/SKILL.md#bounded-project-state-and-owned-name-migration) only to catalog-listed legacy names and the approved project's single `.caldea` or `.calidea` → `.chaldea`. Preserve original bytes in nonclobbering backups. Reject both legacy roots together, an occupied destination, symlinks or special nodes before writes. No arbitrary rewrites, aliases or shims.

Preserve bytes outside AGENTS markers, other markers, authority/DoD, unmanaged user files, and external integrations. Matching installs preserve bytes and mtimes. Preserve actual backups, rollback on partial failure, shared-root concurrency protection, and interoperable legacy/current locks at the project and selected skill root. Never bypass unowned same-name files/symlinks by deleting, forcing, or inserting owner markers. Path changes require actual discovery and user-approved scope. Record actual backup paths, cwd/exits, recovery results, and remaining differences. Manual restoration covers only the approved change.

### Native plugin

Follow [init's native procedure](../init/SKILL.md#4-pinned-source-and-agents-initialization) with actual harness help and the pinned manifest. Update `chal` only in its approved existing scope, never via portable install/check. Compare actual plugin metadata first; refuse newer versions and conflicts. Preserve ownership, backups, rollback and project locks. For approved state migration only, use the selected source's `--project-state-only` check → necessary apply → check, without portable or runtime flags. Separately merge only managed AGENTS routes/version using observed plugin paths; preserve outside bytes and authority. Missing identity or discovery remains unconfirmed/BLOCKED.

## 4. Actual loading and completion

After an approved upgrade, make [init](../init/SKILL.md#harness-and-model-policy)'s one-time harness and model policy offer if the project has no recorded policy. A version check never prompts.

This skill itself is an upgrade target. After replacement reread the new update body. Files on disk do not imply current-session list/memory reload. Perform supported restart/reload in the approved same-project scope, then inspect actual discovery paths and loaded metadata in a **new session**.

For native mode confirm pinned tag/commit or approved development identity, manifest/VERSION, all catalog skills and bundled LICENSE at actual plugin paths, loaded metadata, `/chal:<name>` registration/invocation, corresponding native AGENTS paths/version, and actual backups. **Do not require portable check for native-only.** For portable mode confirm every catalog `chal-<name>/SKILL.md` through actual harness discovery, loaded version, LICENSE, logical AGENTS routing, same-argument check exit 0, and actual backups. Opening a desired absolute file alone proves neither automatic discovery nor native namespace registration.

If a new session is unavailable, report "files upgraded and checked; actual harness loading unconfirmed," not full installation completion. For older copies at other paths inspect precedence/user configuration; do not delete them indiscriminately or restart/change other harnesses/projects.

Append to `context_end`: request/tag/remote, checkout revision/package version, pre-change declarations and metadata/comparison, project/harness/mode/skills-root, migration decisions, every loaded path/metadata, AGENTS changes/check cwd/exits/backups, preserved external settings, unexecuted work/blockers. Record already matching/no newer release/failure too. Upgrade reporting differs from session finalization/handoff; use [respond](../respond/SKILL.md) for user-facing presentation.
