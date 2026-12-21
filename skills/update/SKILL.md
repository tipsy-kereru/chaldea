---
name: update
description: "Inspect installed Chaldea versions read-only or upgrade explicitly approved targets from pinned source, comparing versions before same-scope migration and separating portable checks, native discovery, and new-session loading without automatic downgrade."
metadata: {"version": "0.44.0"}
---
<!-- chaldea:managed-skill:v1 -->

# Installed-version lookup and upgrade

Logical `chal:update`; native `/chal:update`; portable `chal-update`. Reply in the requested language or that of the request (English/Korean); preserve machine fields and IDs. Neither installed metadata nor the [0.44.0 guide](https://github.com/tipsy-kereru/chaldea/blob/v0.44.0/docs/install.md#0-version-pinned-installation-and-upgrades) proves publication.

## Request and authority

Apply [context](../context/SKILL.md) once. Inherit caller/role/authority/task/dispatch/run/round, including upgrades delegated by [init](../init/SKILL.md); no second invocation. Queries, docs and memory grant nothing. Reviewers and lookups ("check version" / "새 버전 있나") inspect only: no prompts, clone, writes or installs. Source development and release operations never authorize installed-copy changes.

Resolve project, harness, native/portable mode, discovered paths, pins and shared impact. Keep custom `--skills-dir`; shared skills affect other projects without updating their AGENTS. Before migration compare managed `Chaldea version: X.Y.Z`, all owned current/legacy metadata and selected VERSION numerically. Use [init's marker rules](../init/SKILL.md#version-first-comparison-and-migration): absence is unversioned legacy, never permission to downgrade. Malformed, duplicate or conflicting evidence or ambiguous ownership blocks writes. Record VERSION only after success.

For `chal:doctor` or installation `chal:status` run only the [local diagnostic](#managed-portable-projects) and report; no release or companion queries. No new MCP/hooks/servers, plugin/portable switch, global auth/settings, provider transfer or automatic merge. Reuse approved SSH/HTTPS authentication without exposing secrets.

At a version check, follow the [optional Ponytail companion check](https://github.com/tipsy-kereru/chaldea/blob/v0.44.0/docs/install.md#ponytail-companion-check) and, for an installed pstack, the [pstack companion check](https://github.com/tipsy-kereru/chaldea/blob/v0.44.0/docs/install.md#pstack-companion-check) (or the same sections in the selected checkout). Reuse unchanged comparisons less than a week old. Report the installed and candidate versions per harness; offer an update only for a confirmed older copy. Neither companion is installed or upgraded on Chaldea authority. Lean is not a companion: a version check reports elan and the stable Lean toolchain against their latest releases, and an approved upgrade also upgrades them with the [Lean toolchain procedure](https://github.com/tipsy-kereru/chaldea/blob/v0.44.0/docs/install.md#6-lean-toolchain) (D022).

## 1. Select an actual release

Respect the project pin or explicit tag/source. For latest stable, only with network approval query remote tags read-only:

```bash
git ls-remote --tags --refs git@github.com:tipsy-kereru/chaldea.git
```

Among stable `refs/tags/vMAJOR.MINOR.PATCH` names with no unnecessary leading zeros, compare three integer components and choose the greatest SemVer: `v0.44.0 > v0.9.9`, not lexical/date/output order. Exclude `-rc`/`-beta`/`+build` by default; `--refs` omits peeled `^{}` rows. Actual remote tags do not require GitHub Release entries. Never substitute main for the latest release.

Offline, failed or empty: latest unconfirmed; report verified local choices only. Never bypass host-key checks. Lookup ends with current/candidate/difference/limits. Stop on lower targets. Recovery needs separate approval and compatibility guidance; never force.

## 2. Pin source and read its contract

Only for an approved remote upgrade clone the selected tag into an unused path. Never overwrite modified checkouts. Before installation checks use its verified platform archive or build `cargo build --release --locked -p chaldea-install` for skills alone.

```bash
git clone --branch <selected-tag> --single-branch git@github.com:tipsy-kereru/chaldea.git <unused-checkout>
# In the pinned checkout:
git describe --tags --exact-match
# For all installer calls switch to the verified matching extracted archive
# root (required for --runtime-dir), or use the built skills-only checkout.
bash install.sh --help
bash install.sh --version
```

Match peeled commit to HEAD (`describe` alone is insufficient), tag to VERSION, installer and every catalog skill. Read that checkout's install section 0, changelog and environment requirements. Stop on disagreement. For approved local source record path/revision/dirty identity instead of claiming a release.

## 3. Upgrade only the selected mode and scope

### Managed portable projects

Use the verified platform package or trusted private `HOME/bin/chaldea` (`.exe` on Windows); optional `--home ABS` selects the approved Chaldea root. `chaldea doctor [--project PATH] [--json]` inspects without fetching, repairing or launching. Follow [init](../init/SKILL.md#version-first-comparison-and-migration) for location versus version decisions.

- From the matching archive use `bash install.sh install --global` or, from the approved new package, `bash install.sh update --global`. Preview the root and per-user registration before approval. For an unregistered custom root supply `--home ABS`; add `--no-register` only for an isolated install. Never replace a conflicting registration. The installed CLI accepts `--from ABS` for a matching package. Adding a version selects no projects.
- `chaldea update --project PATH [--to X.Y.Z]` keeps location; `--to` targets an upgrade, not a persistent pin. For `chaldea update --projects [--select PATH ...]` use `projects.json` only as inventory. Never scan or change unselected projects. Approve, back up, check and report each separately.
- For each change preview `--check` → only after approval replace with `--yes` → repeat `--check` with identical targets (exits below). Preserve pins, older packages and engines. Defer switching during active, pending or uncertain work. Registered hosts require separate reconciliation; never move checkpoints or renew budgets.

### Portable

For direct installs and existing custom roots keep installer cwd, project, target and skills root:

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

For a [registered host](https://github.com/tipsy-kereru/chaldea/blob/v0.44.0/docs/install.md#registering-a-workflow-host), retain the approved `--workflow-host ABS` with `--runtime-dir` throughout. Reconcile every affected worktree before replacing a shared engine. Confirm changed policy/limits separately. Verify `ENGINE handoff --worktree ROOT` returns the agreed binding; an engine-only check is insufficient.

The Python v0.12.0 installer copied no scripts into portable roots. For an explicitly approved, stopped, separate v0.12.0 package only, include `--legacy-python-root <retired-package>` in all three commands above. Review `LEGACY_MANAGED` paths, require exact ownership hashes and preserve the reported backups. Follow the selected Rust guide's Python retirement procedure; never infer this path or delete Python files by extension.

Update catalog-owned `chal-<name>/SKILL.md`, bundled respond LICENSE and managed AGENTS markers, version and routes. Apply [init's bounded migration](../init/SKILL.md#bounded-project-state-and-owned-name-migration) only to catalog-listed legacy names and the approved project's single `.caldea` or `.calidea` → `.chaldea`. Preserve original bytes in nonclobbering backups. Reject both legacy roots together, an occupied destination, symlinks or special nodes before writes. No arbitrary rewrites, aliases or shims.

Preserve bytes outside AGENTS markers, other markers, authority/DoD, unmanaged user files, and external integrations. Matching installs preserve bytes and mtimes. Preserve actual backups, rollback on partial failure, shared-root concurrency protection, and interoperable legacy/current locks at the project and selected skill root. Never bypass unowned same-name files/symlinks by deleting, forcing, or inserting owner markers. Path changes require actual discovery and user-approved scope. Record actual backup paths, cwd/exits, recovery results, and remaining differences. Manual restoration covers only the approved change.

### Native plugin

Follow [init's native procedure](../init/SKILL.md#4-pinned-source-and-agents-initialization) with actual harness help and the pinned manifest. Update `chal` only in its approved existing scope, never via portable install/check. Compare actual plugin metadata first; refuse newer versions and conflicts. Preserve ownership, backups, rollback and project locks. For approved state migration only, use the selected source's `--project-state-only` check → necessary apply → check, without portable or runtime flags. Separately merge only managed AGENTS routes/version using observed plugin paths; preserve outside bytes and authority. Missing identity or discovery remains unconfirmed/BLOCKED.

## 4. Actual loading and completion

For a global-only change report the package check, not project activation. After project upgrade apply [init's policy offer](../init/SKILL.md#harness-and-model-policy). Checks never prompt.

This skill itself is an upgrade target. After replacement reread the new update body. Files on disk do not imply current-session list/memory reload. Perform supported restart/reload in the approved same-project scope, then inspect actual discovery paths and loaded metadata in a **new session**.

For native mode confirm pinned tag/commit or approved development identity, manifest/VERSION, all catalog skills and bundled LICENSE at actual plugin paths, loaded metadata, `/chal:<name>` registration/invocation, corresponding native AGENTS paths/version, and actual backups. **Do not require portable check for native-only.** For portable mode confirm every catalog `chal-<name>/SKILL.md` through actual harness discovery, loaded version, LICENSE, logical AGENTS routing, same-argument check exit 0, and actual backups. Opening a desired absolute file alone proves neither automatic discovery nor native namespace registration.

If a new session is unavailable, report "files upgraded and checked; actual harness loading unconfirmed," not full installation completion. For older copies at other paths inspect precedence/user configuration; do not delete them indiscriminately or restart/change other harnesses/projects.

Append to `context_end`: request/tag/remote, checkout revision/package version, pre-change declarations and metadata/comparison, project/harness/mode/skills-root, migration decisions, every loaded path/metadata, AGENTS changes/check cwd/exits/backups, preserved external settings, unexecuted work/blockers. Record already matching/no newer release/failure too. Upgrade reporting differs from session finalization/handoff; use [respond](../respond/SKILL.md) for user-facing presentation.
