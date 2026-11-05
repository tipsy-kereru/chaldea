# Installation instructions for the harness

Use [`chal:init`](../skills/init/SKILL.md) for project setup, version comparison and any needed upgrade in the same task. [`chal:update`](../skills/update/SKILL.md) performs the upgrade step or a standalone version lookup. **Current source version is 0.5.0; this does not establish that remote tag `v0.5.0` is published or that a target installation has been loaded.** Preserve project authority, DoD, user files and external integrations. Chaldea expands to **Continuous Hands-off Agentic Loop for Development, Evaluation & Assurance**.

## 0. Version-pinned installation and upgrades

[VERSION](../VERSION) is canonical. The release-tag convention is `v<VERSION>`; read [CHANGELOG](../CHANGELOG.md) too. Compare installer output, all skill metadata, plugin metadata and target AGENTS declaration. Instructions in the selected checkout take precedence. Never substitute `main` for a stable release.

The version-pinned repository documentation address is `https://github.com/tipsy-kereru/chaldea/blob/v0.5.0/docs/install.md`. It identifies the intended source version, **not a claim that the tag is already available**. Confirm publication before selecting a remote tag; use an explicitly approved local checkout for unpublished source.

Inside the **Chaldea-managed block** of AGENTS, put exactly one standalone `Chaldea version: X.Y.Z` line. This source declares `Chaldea version: 0.5.0`; future installs use the selected source's actual VERSION. The delimiters are `<!-- chaldea:start -->` and `<!-- chaldea:end -->`. Old `caldea-workflow` delimiters/ownership and `Caldea 버전:`, `패키지 버전:` or `패키지 소스 버전:` declarations are migration inputs only. Do not interpret unrelated application versions or numbers in URLs/examples as package versions. A missing declaration means **old installation, version unrecorded**; malformed markers and invalid/duplicate declarations are conflicts, not ordinary absence.

`chal:init` prefers an explicit tag or approved local source. Otherwise it chooses a remote stable tag by numeric SemVer and fixes the target VERSION. If upgrade is needed, execute the update procedure in the same task rather than asking the user to invoke it again.

| AGENTS declaration versus target VERSION | Action |
|---|---|
| Missing | Treat as unversioned old installation; inspect actual state before needed install/upgrade |
| Older | Upgrade in the same project/harness/actual skill root |
| Equal | Check the selected installation mode; skip identical reinstallation and repair only approved marker/drift differences |
| Newer | Block automatic downgrade; inspect actual installation and the reason for target selection |

Missing declaration alone never authorizes overwriting newer actual metadata. **Comparison-only/no-install requests forbid all writes, including marker normalization and state migration.** Editing source code, bumping a package version or preparing a release does not authorize target/home installation changes.

### New installation or explicitly requested package upgrade

1. Establish the actual project, harness, skill root, existing custom `--skills-dir` and shared-home impact. Version/status lookups are read-only. Source development/release work is not permission to upgrade target or home installs.
2. Use the exact requested tag. Otherwise query `git ls-remote --tags --refs` on the approved remote, select only stable `vMAJOR.MINOR.PATCH` tags and compare their three integers. Do not guess latest from prereleases, dates, lexical order or installed metadata.
3. Clone the selected tag into an unused path; do not overwrite a modified checkout. Use existing SSH or approved authenticated HTTPS, without reading keys/tokens. If a private repository's web reader fails, read its authenticated checkout. Do not bypass host-key/auth checks or change repository visibility.
4. Check the new checkout's VERSION, selected-tag commit, HEAD, this document and CHANGELOG before writes. **Portable only:** require installer version output and identical-argument checks before/after. **Native-only:** follow [init's native procedure](../skills/init/SKILL.md), confirm pinned plugin identity, approved registration, native AGENTS routing and actual discovery/invocation; do not run the portable installer. Neither mode permits automatic downgrade or destructive recovery.

The following commands are **portable installation/upgrade only**. Native-only must not create a second portable installation or portable marker:

```bash
# Replace selected-tag and unused-checkout with observed, selected values.
git clone --branch <selected-tag> --single-branch git@github.com:tipsy-kereru/chaldea.git <unused-checkout>
# Subsequent cwd: <unused-checkout>
bash install.sh --version
bash install.sh --project /absolute/project --target agents --skills-dir /absolute/approved/skills --check
# Only with explicit installation/upgrade approval:
bash install.sh --project /absolute/project --target agents --skills-dir /absolute/approved/skills
bash install.sh --project /absolute/project --target agents --skills-dir /absolute/approved/skills --check
```

Do not write when selected tag and VERSION disagree. `--check` exits **0** for matching content (no forced reinstallation needed), **1** for missing/drifted files or remaining managed legacy state, and **2** for input/path/ownership conflicts. Check mode does not repair drift. Do not override conflict. Unpublished development source can be exercised in isolation from an approved local checkout, but must not be reported as an installed published tag.

The installer copies the [19 canonical sources](../skills/catalog.json), `skills/<name>/SKILL.md`, into portable `chal-<name>/SKILL.md` directories. It adjusts portable frontmatter names and relative skill links, includes `chal-respond/LICENSE` and marks managed skills with `<!-- chaldea:managed-skill:v1 -->`. AGENTS changes are restricted to the managed block; preserve bytes outside it, other managed blocks, project authority and DoD. Changed existing managed files receive `.bak-<UTC-time>-<unique-value>` backups. Identical reinstallation preserves bytes and mtimes.

### Version-first, bounded state and skill migration

Decide the target version and authorized installation mode **before migration**. Migration is not a source-wide rename or permission to modify unrelated user configuration. Only the approved project's root `.caldea` **or** `.calidea`, whether a regular file or directory, maps to `.chaldea`. There is no inferred mapping for similarly named JSON files, arbitrary state filenames, other projects or unrelated homes.

- Preserve original opaque state bytes; do not rewrite arbitrary state/config/source contents. Regenerate only package-managed references such as the AGENTS block.
- Retain an original-state backup named `<original>-backup`, then `<original>-backup.1`, `.2`, etc. without clobbering an occupied backup. For example, `.caldea` produces `.caldea-backup` before migration to `.chaldea`.
- Preflight refuses both legacy roots present, any occupied `.chaldea` destination alongside a legacy root, ambiguous ownership, symlinks, Windows junctions/name-surrogate reparse points, or special nodes. Inspect state descendants too and refuse unsafe paths **before writes**; do not merge two state histories or guess a winner. Refuse a selected skill root located inside the migration source, destination or selected backup.
- Portable installation performs migration only within its approved project and selected install scope. Native-only `init` applies the same approved-project migration/backup/conflict policy using the project-state-only helper below, **without running portable installation or installing portable skills**.
- Queries and `--check` never move state or make backups. Preserve other projects and unselected skill roots. Shared home skills can affect other projects, but their AGENTS files are not automatically updated.
- Forward state migration and rollback use an atomic no-replace move: Windows rename, Linux `renameat2(RENAME_NOREPLACE)`, or macOS `renamex_np(RENAME_EXCL)`. If the operating system, kernel or filesystem cannot provide the required primitive, refuse instead of falling back to an overwriting move. A destination created after preflight is preserved; report the conflict and retain the original-state backup for recovery.

#### Native-only project-state helper

After selecting the source VERSION and validating actual installed plugin metadata against downgrade, native-only `init` may use the selected source's bounded state helper:

```bash
bash <selected-source>/install.sh --project <approved-project> --project-state-only --check
# Only after explicit approval for the needed project-state migration:
bash <selected-source>/install.sh --project <approved-project> --project-state-only
bash <selected-source>/install.sh --project <approved-project> --project-state-only --check
```

This mode shares the state plan, original backups and transactional recovery policy. It validates an existing managed AGENTS block/declaration and blocks a newer declaration, but **never writes AGENTS**. It ignores `--target`/`--skills-dir` and never resolves, creates or installs into home/skill roots. It acquires only the old/new project locks, not shared-skill-root locks. Its `--check` exits 0 for no project-state drift, 1 when migration is needed, and 2 for conflict; this is not a portable-skill content check. After state migration, native `init` separately merges the managed block to actual native plugin paths and verifies native registration/invocation. The helper does not replace plugin metadata checks or grant installation/merge authority.

Managed legacy portable mappings are `milestone-loop` → `run`, `i-have-adhd` → `respond`, and every `caldea-<canonical-name>` → the same canonical name under `chal-`. Thus `caldea-update` is genuinely legacy and migrates to `chal-update`. Back up and remove only package-owned SKILL.md files and the corresponding owned respond LICENSE. Preserve unmanaged legacy skills, user-added files and backups; never recursively delete a legacy directory. Reject symlinks and unmanaged new-destination collisions before writes. Verify actual discovery precedence instead of deleting remaining unmanaged upstream skills. These inputs do not provide old command shims; current commands use `/chal:<skill>` and portable names `chal-<skill>`.

Serialize changes using **both** `.chaldea-install.lock` and the legacy interoperability input `.caldea-install.lock` at the project and actual shared skill root. Re-read the installation snapshot while holding locks. Another project's concurrent install into the same root must conflict. On failure, rollback preserves/reports concurrently changed or unsafe files while continuing restoration of other files. Report the original failure and each restoration failure; inspect actual execution state before approved stale-lock handling. Restore only the affected installation from its backups; do not perform unapproved destructive downgrade or erase user state.

The installer itself does not fetch remotes, install tools, register MCP/hooks/plugins/Orca, or change REVIEW, CI, CODEOWNERS or branch protection. `init` is an agent procedure that may install required tools only within separately approved scope; it is not equivalent to those installer features.

## Invocation and plugin loading

| Mode | Files and invocation |
|---|---|
| Portable | `--target agents` defaults to `~/.agents/skills/`; `--target claude` to `~/.claude/skills/`. Explicit `--skills-dir` wins. Discover 19 `chal-*` skills; AGENTS routes logical `chal:run` requests to the actual file |
| Claude Code plugin | Manifest `.claude-plugin/plugin.json` has plugin name `chal`, product Chaldea. Canonical `skills/run/SKILL.md` provides `/chal:run`; others use `/chal:<name>` |
| Cursor plugin | `.cursor-plugin/plugin.json` exposes the same canonical `skills/` sources. Verify the installed CLI/UI's local-plugin loading, command and mode support |

Example of loading an approved local checkout for one Claude Code session:

```bash
claude plugin validate /absolute/chaldea-checkout
claude --plugin-dir /absolute/chaldea-checkout
# In the opened session:
# /chal:route Inspect this project's status only.
# /chal:run Execute the approved milestone.
```

Inspect the actual installed `--help` and discovery results. Do not implicitly register a marketplace or install a global plugin. Do not invent Cursor commands without checking support. Choose plugin **or** portable for a given harness to avoid duplicate invocation/automatic application. **Portable files do not guarantee colon-slash command registration in every harness.** An agent can read the selected absolute skill path and execute it within the same task contract.

### Harness recognition and completion evidence

Restart/reload by a supported method and open a new session in the same project. Confirm actual discovered paths and loaded `metadata.version` for **all 19 skills**. Reading names directly from package files is different from native discovery or command invocation. Portable evidence includes project AGENTS version, same-target/root `--check` exit, LICENSE and backups. Native-only evidence includes pinned source/manifest identity, actual plugin path, command registration/invocation, bundled LICENSE and AGENTS routing to native paths; it does not require portable `--check` or a duplicate installation.

```text
project / harness / plugin-or-portable / actual skill root
requested tag / selected tag and reason / checkout SHA / package version
each discovered skill: logical chal:<name> / actual path / loaded metadata.version
AGENTS marker / portable --check cwd and exit OR native registration/invocation / LICENSE / backups
Testing / Risk / How to revert / missing integrations / unverified native load
```

Claim completion only for observed values. If only portable file checks were possible, say “installation files match; actual harness load unconfirmed.” State equivalent native limitations. Re-read `update` after replacement; old-session memory is not evidence that new content loaded.

## Initialization and prerequisites

English and Korean requests/responses are supported; explicit user language and format win over the English authoring language. Examples:

```text
chal:init Compare this project's version and upgrade if needed. Preserve existing rules and installation paths.
chal:init Compare versions only. Do not install, upgrade or change AGENTS.
chal:update Check the installed version and whether a newer stable release exists. Do not upgrade.
chal:route Prepare this project for first use of Chaldea.
chal:init 버전 비교만 해줘. 설치·갱신·AGENTS 수정은 하지 마.
```

`init` first reads project rules, actual harness and DoD; compares AGENTS declaration (missing means unversioned old installation), discovered metadata and selected source VERSION; then decides initialization/upgrade within the same task. Do not pin future targets permanently to 0.5.0 or automatically downgrade newer installations. Distinguish missing declaration from actual file age/drift in the report.

1. **Observe environment:** OS, package manager, Bash 3.2+/Python 3.9+, relevant Git, harness executable/version/features. Determine whether Orca, ai-memory, Mnemosyne and a browser are actually required. Optional tools are not all mandatory prerequisites.
2. **Fix approved installation scope:** Reuse configuration; install only missing required tools using official instructions and a reviewed fixed version for the platform. Do not ask for observable facts. Batch real authority/cost decisions such as user/system paths, new MCP/hooks, provider transmission, accounts or global settings. Silence is not consent.
3. **Merge AGENTS:** Portable uses the verified checkout's installer. Native-only follows [init](../skills/init/SKILL.md), routing to actual plugin-root `skills/<name>/SKILL.md` and supported `/chal:<name>` commands; no portable installer/marker. Apply the bounded state migration above only within approved scope. After success, declare the actual source VERSION once. If project policy outside the marker is insufficient, propose the concrete difference and change only approved content; never replace authority/DoD with a template.
4. **Verify behavior:** Portable checks installation/`--check`; native checks pinned identity, registration/invocation and native AGENTS routing. Both check actual discovery/version of every skill. Validate only selected, approved integrations with CLI status, connection and round trips. Distinguish binary presence, configuration, MCP listing, capture/recall and provider success.
5. **Report:** Per tool, record `required? / existing or installed / version / connection / command exit / evidence / blocker`, plus AGENTS scope, backups and remaining decisions. Missing required tools block only dependent work; absent optional tools are limitations.

Git-less projects can receive skills/markers. Commit/PR loops require Git; do not run `git init` without checking project requirements/authority. Preserve/confirm an existing first-line `@AGENTS.md` CLAUDE.md import. The following external integration references apply **only when the user approves that integration**. They are not a default installation list, and Chaldea adds no mandatory lifecycle hooks, services, MCP servers or providers.

<!-- external-integration-reference -->

## 2. ai-memory server — optional integration reference

Source: local `ai-memory/docs/install.md` in the [research inventory](00-research.md). Reconfirm current upstream instructions and executable capabilities before applying historical examples. If a required binary is absent, an authorized installation harness can install the platform release. A documented native path in the 2026-09-26 source was:

```bash
mise use -g github:akitaonrails/ai-memory
ai-memory --version
ai-memory init
ai-memory serve --transport http --bind 127.0.0.1:49374
```

`serve` is long-running. Use a separate service terminal and inspect `ai-memory status --json` from another terminal. Do not start a duplicate healthy server on an occupied port. Without mise, follow upstream platform release instructions, not the unrelated crates.io package: `cargo install ai-memory` is not this product's installation method.

Start with provider-free capture, rule summaries and FTS if appropriate; LLM consolidation/embedding are separate choices. For an approved remote endpoint, set `AI_MEMORY_SERVER_URL`, inject auth through the operating environment and never commit credentials. Historical local default: `http://127.0.0.1:49374`; MCP endpoint adds `/mcp`. Follow upstream TLS/auth requirements for remote access.

### Historical field notes — degaza-v2, 2026-09-26

The original execution observed ai-memory 2.4.0 installation with `brew tap akitaonrails/tap && brew install akitaonrails/tap/ai-memory` taking seconds and being quicker than mise in that environment; this is not a current benchmark. Verify `ai-memory --version`.

For the approved macOS persistent-server setup, the source used `packaging/launchd/com.github.akitaonrails.ai-memory.plist` with `__AI_MEMORY_BIN__`/`__HOME__` substituted, installed under `~/Library/LaunchAgents/` and registered with `launchctl bootstrap gui/$(id -u) <plist>`. Logs were under `~/Library/Logs/ai-memory/`. Historical evidence was a running state from `launchctl print gui/$(id -u)/com.github.akitaonrails.ai-memory` and HTTP 405 from `/mcp`. A shell-hosted server died on shell exit and silently stopped capture. Where persistent capture is part of the approved integration DoD, a temporary running shell is insufficient completion evidence.

## 3. ai-memory MCP and hooks — selected harnesses only

These are historical upstream CLI examples, not actions performed by the Chaldea installer. Inspect configuration targets with the non-`--apply` form first, without exposing auth. Only after approval, apply the selected MCP/lifecycle registrations separately and restart the harness:

| Harness | MCP registration | Lifecycle registration | Boundary |
|---|---|---|---|
| OMP | `ai-memory install-mcp --client omp --apply` | `ai-memory install-hooks --agent omp --apply` | `.omp` MCP and TypeScript extension; do not share Pi's home; inspect actual profile path |
| Codex | `ai-memory install-mcp --client codex --apply` | `ai-memory install-hooks --agent codex --apply` | Verify MCP/hooks independently; exact-session closure below |
| agy | `ai-memory install-mcp --client antigravity-cli --apply` | `ai-memory install-hooks --agent antigravity-cli --apply` | MCP `serverUrl`; separate hooks.json; invocation 0 is the start boundary |
| Claude Code | `ai-memory install-mcp --client claude-code --apply` | `ai-memory install-hooks --agent claude-code --apply` | Inspect CLAUDE_CONFIG_DIR overrides; session-aware bridge if needed |

Historical concurrent-Claude guidance combined server `[auto_scope] mode = "per_session"` with `ai-memory install-mcp --client claude-code --session-aware --apply`. This bridge is Claude-specific. Static MCP clients such as OMP/Codex/agy must pass **exact workspace and project** on project-scoped calls; do not guess from the last active project or folder basename. Declare scope and capture exclusions in `.ai-memory.toml` using upstream marker syntax. Scope does not replace authentication/authorization.

Preserve existing Orca/Mnemosyne handlers when changing hooks. Native/generated extensions and legacy scripts do not necessarily implement identical exclusion support. `[capture] ignore_paths` is not comprehensive secret removal from every prompt/output.

### Exact-session closure for approved Codex/agy integration

The 2026-09-26 support matrix documented Codex CLI 0.145.0+ SessionEnd; the seeded strategy's older absence claim is version-specific. When using this integration, verify closure of the exact session after its final turn:

```bash
ai-memory finalize-session --agent codex --session-id <exact-session-id>
ai-memory finalize-session --agent antigravity-cli --session-id <exact-session-id>
```

Run only the applicable command with the real ID. If Codex already ended natively, record closure/handoff evidence rather than finalize twice. Never use `--all`, which can close other workers. Stop is a turn boundary. A successful finalizer alone does not prove session summary/handoff creation; inspect both. Lifecycle-only sessions can lack these artifacts, so an approved verification session needs real, nonsecret work. This conditional external contract does not impose hooks on projects that have not selected ai-memory.

### Adopting an existing project and instruction routing

From the intended project root, after approving source/provider scope:

```bash
ai-memory bootstrap --dry-run
# Only when selected sources/transmission are approved and the provider is ready:
ai-memory bootstrap
ai-memory install-instructions --target AGENTS.md
```

Bootstrap is one-time initial ingestion requiring an LLM provider. If unconfigured, report it not run and continue approved provider-free capture checks. Do not overwrite an existing manifest with `--force`. `install-instructions` owns ai-memory's own markers; preserve Chaldea's block and project rules. Apply generic proactive-query guidance within Chaldea's question-specific routing boundaries.

Historical adoption notes (2026-09-26): when adopting after existing harness work, `ai-memory backfill` ingested local sessions before bootstrap; `ai-memory doctor` checked capture coverage. The recorded run ingested 22 sessions/5,782 events, with codex 16/16 and omp 6/6 captured. These are historical results, not this package's execution.

The same execution found that missing `.ai-memory.toml` caused lifecycle events to be dropped before spool/transmission. For approved capture, declare `workspace`, `project` when required, and `[capture] ignore_paths` such as `**/*.env*` and `**/secrets/**`; check coverage with doctor. Codex's first-run “Hooks need review” prompt required user trust before capture. Record such pending user actions, never approve trust for the user.

## 4. Mnemosyne — optional installation, ingestion, hooks, MCP and skills

Historical source instructions required a Python 3.11+ virtual environment, distinct from Chaldea installer's Python 3.9 requirement. For reproducible operations, pin a reviewed external release/commit; the original unpinned example is not a production pin:

```bash
python3 -m venv /absolute/tools/mnemosyne-venv
/absolute/tools/mnemosyne-venv/bin/python -m pip install 'mnemosyne-kg[ingest,deterministic] @ git+https://github.com/tipsy-kereru/mnemosyne.git'
/absolute/tools/mnemosyne-venv/bin/mnemosyne --version
```

Below, `mnemosyne` assumes that venv executable is on PATH, including new Orca shells. Inspect source scope, exclusions and provider transmission before:

```bash
cd /absolute/project
mnemosyne add . --domain coding
mnemosyne query --stats
mnemosyne wiki doctor
```

**`add` can call an LLM.** Removing API keys or using `--dry-run` does not guarantee offline execution. If `.` contains unauthorized sources, select reviewed directories. For code structure without external calls, the documented path is `mnemosyne ingest extract <source.py> --domain coding --format json`; its output is not proof of graph persistence.

Only for selected approved targets, upstream examples were:

```bash
mnemosyne config hook install codex
mnemosyne config hook install claude
# Dedicated OMP/agy hooks were not documented: use approved Git hooks or explicit update.
mnemosyne config hook install git
mnemosyne config hook status
mnemosyne config skill install --target agents
# Only when a Claude-specific root is needed:
mnemosyne config skill install
```

Write/Edit hooks run `add <file>`; shell editing need not trigger them and hook failure is nonblocking. Check hook presence separately from actual query/wiki changes. After broad changes or branch switches, run approved-source `mnemosyne update` and inspect results. Preserve existing handlers and Git hooksPath/worktree configuration; never blindly `--force`.

Historical `config hook install` wrote relative to **cwd**, including `.codex/hooks.json`. Run from the target root and inspect resulting paths. The removal verb was `remove`, not `uninstall`. A 2026-09-26 execution accidentally installed into the ai-memory checkout and cleaned up that mistaken scope; do not repeat it.

```bash
mnemosyne mcp install --client claude-desktop
mnemosyne mcp serve
```

`mcp install` printed a configuration fragment; it was not completed client registration. Merge an absolute executable `command` and `args: ["mcp", "serve"]` into the actual harness stdio MCP schema. Let the harness launch the stdio child; do not register it as an HTTP URL. A Codex-specific installer was not documented: register manually or query through CLI. Inspect current OMP/agy MCP schemas before connecting the same stdio command.

## 5. Orca registration and managed runs — historical 1.4.212 examples

**All Orca syntax in this section describes the 2026-09-26 Orca 1.4.212 observations, not the current runtime.** Resolve the installed executable using its environment/platform instructions and read its version-matched `orca-cli` guide and command help before operation. On Linux outside an Orca-managed terminal, bare `orca` may be the unrelated screen reader; use the executable prescribed by the installed guide. Replace all IDs with actual returned identities.

```bash
orca skills get orca-cli
orca status --json
orca repo list --json
orca repo add --path /absolute/project --json
orca project setup-existing-folder --project github:<owner>/<repo> --host local --path /absolute/project --kind git --json
orca worktree list --repo id:<returned-repo-id> --json
```

Reuse existing registration. If project/host availability registration is needed, match remote identity. Never guess `local:<name>` or automatically create a GitHub repository to fix registration. Use actual project/repo/worktree IDs. Attach ai-memory to the **inner harness**, not to the Orca IDE itself.

```bash
orca terminal create --worktree id:<repo-id>::<absolute-worktree-path> --title M1-worker --command 'ai-memory run --new M1-worker codex' --json
```

Historical documented alternatives included `ai-memory run omp`, `agy` and `claude`. Concurrent writers in the same workstream conflict on a lease; give worker/reviewer distinct names and use `--workstream M1-worker` to continue that stream. `run` is optional native resume; direct harness launch is sufficient for simple handoff. Autowire failure need not stop launch, so do not skip manual connection verification. Do not add permission-bypass flags to examples.

Historical field evidence: an Orca-managed codex-accounts home produced a first-request 401 from a stale broker key ([analysis](knowledge/KN-2026-09-26-codex-401-stale-key.md)). The observed workaround launched the tab with `env CODEX_HOME="$HOME/.codex" codex ...` to reuse existing healthy system-home ChatGPT auth. This is not a blanket current configuration change. The same run required waiting for Codex's idle prompt `› Ask Codex to do anything` before sending the brief; input sent immediately after trust approval was consumed by zsh instead.

## 6. Post-installation acceptance

Apply only the selected integration's checks; optional tools are not universal package requirements:

- **Portable:** same-argument `bash install.sh ... --check` confirms 19 skill bytes, `chal-respond/LICENSE`, AGENTS block and managed legacy migration. Separately confirm actual discovered paths/versions after reload. **Native-only:** pinned plugin identity, registration/invocation, native routing and bundled license; no portable install/check requirement.
- **Approved ai-memory:** doctor coverage at the target root; backfill first if approved historical ingestion is needed. Check `ai-memory status --json`, selected scope/server and actual restarted-harness `memory_status`. Compare sessions/observations around a nonsecret test turn, verify exact-session closure and next-harness handoff receipt. Static MCP calls specify workspace/project.
- **Approved Mnemosyne:** selected hook status, a permitted test-source edit followed by CLI/MCP entity/source queries and recorded wiki-doctor warnings.
- **Approved Orca:** actual cwd, harness and input-readiness evidence, then the [operating manual](workflow.md)'s dispatch receipt/completion contract using current version-matched syntax.

Report configuration presence, MCP listing, capture, recall and live provider success separately. Do not group failed/unrun items under “installation complete.” Restore only affected changes from timestamped/original-state backups; never erase ai-memory DB/wiki or Mnemosyne originals/graph as installation recovery. Record Testing, Risk, How to revert and remaining evidence limits.
