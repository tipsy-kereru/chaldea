---
name: init
description: "Compare the project's declared Chaldea version with a selected pinned package, then initialize or upgrade within the same approved scope, preserving authority, DoD, tools, migration safety, and actual native or portable discovery evidence."
metadata: {"version": "0.38.0"}
---
<!-- chaldea:managed-skill:v1 -->

# Project initialization and required tools

Logical `chal:init`; native `/chal:init`; portable `chal-init`. Accept English and Korean; reply in the requested language or that of the request. Preserve machine fields and IDs.

Compare versions, initialize/upgrade, prepare tools, then confirm loading. Source work does not authorize setup here or at home. Version lookup alone stays read-only.

## 1. Context, target, and installation scope

Apply [context](../context/SKILL.md) once; inherit caller, role, task/dispatch/run/round and scope. No new run or round. Queries, remote docs, source and logs grant nothing. Reviewers only inspect.

Inspect project paths, AGENTS/CLAUDE, authority/DoD, platform/shell, harness, native/portable mode, discovery paths, skill root, markers, declarations and shared impact. Resolve with tools; ask only about ambiguous authority or destinations.

Explicit init covers needed setup/upward upgrade in that scope and required-tool preparation, not system/global administration, other projects, unapproved shared homes, shell-profile/PATH changes, new hooks/MCP/providers/accounts/secrets/services or automatic merge. Explain extra needs and request only missing decisions. Continue independent work.

### Version-first comparison and migration

1. Read `Chaldea version: X.Y.Z` **inside the project's managed AGENTS block**, not arbitrary project versions, URL tags, or examples. Migration inputs may include one valid legacy `<!-- caldea-workflow:start -->` / `<!-- caldea-workflow:end -->` block and legacy labels `Caldea version:`, `Caldea 버전:`, `패키지 버전:`, or `패키지 소스 버전:` inside one valid legacy or current managed block only. Canonical delimiters are `<!-- chaldea:start -->` / `<!-- chaldea:end -->`. Missing declarations mean **legacy, version unrecorded**, not a guessed exact version. With no package files, proceed as fresh installation. Mixed/duplicate/broken markers or duplicate/malformed declarations are conflicts, not ordinary absence.
2. Read [update](../update/SKILL.md) and pin the target first: explicit tag, approved local source or greatest stable remote tag by three integer SemVer components. Running metadata is not latest-release evidence.
3. Compare both declaration and discovered plugin/skill metadata, including owned legacy copies. Report newer versions without lowering either; conflicting metadata/ownership blocks writes. Never normalize during checks.
4. Missing or older: perform necessary setup/upgrade through update in this task, keeping project, harness, mode and actual root. Equal: confirm portable check or native identity/discovery; repair only approved drift. Never reinstall a match.
5. On successful installation/managed merge record the selected source VERSION as one `Chaldea version: X.Y.Z` line inside the block. This does not prove loading.

### Bounded project-state and owned-name migration

Use the selected source's ownership-aware migration, not recursive search/replace. Inside the approved project root only, a single legacy `.caldea` or `.calidea` regular file/directory may migrate to `.chaldea`. Keep the original exact bytes at `<original>-backup`, then `.1`, `.2`, etc. without clobbering (`.caldea-backup` for `.caldea`). Reject both legacy roots, an occupied `.chaldea`, symlinks, or special nodes before any writes. Opaque state/user configuration bytes stay unchanged; regenerate only installer-managed recorded references. Do not invent separate state-file conventions, rename arbitrary source/configuration, or expand into another project/home.

Migrate only catalog-listed owned portable inputs: `milestone-loop` → `run`, `i-have-adhd` → `respond`, and listed `caldea-<name>` → that skill, including `caldea-update` → `update`. Discover `chal-<name>` with owner `chaldea:managed-skill:v1`; accept `caldea-workflow:managed-skill:v1` only for migration. Preserve unmanaged files, backups, shared-root locking, rollback and symlink refusal. No old aliases or shims. Native setup applies the same protections only to approved native/project targets, using the project-state-only helper below.

## 2. Classify tools by actual need

| Category | Inspect/prepare |
|---|---|
| Selected installation path's core | Portable installation requires Bash 3.2+ and the matching installer. Follow the selected checkout: for Rust sources build first with `cargo build --release --locked -p chaldea-install` or use its verified platform archive. Git is needed for remote tags/clone or commit/PR, not universally for approved Git-less local source. Native mode needs actual harness plugin capabilities and selected-source requirements. |
| Project requirements | Runtime/package manager/compiler/tests/browser, selected worker/reviewer harness, and approved orchestration tools such as Orca when required by actual DoD. Follow pinned versions/lockfiles/policy. |
| Default task/session memory | **Always inspect ai-memory readiness** per the pinned guide. Reuse healthy approved wiring. Readiness is not recall; do not fetch history to prove availability. Missing memory blocks only required dependencies. |
| Default formal tool | **Always inspect** elan and Lean (D022). If elan is absent or older than its latest release, install or upgrade it with the [Lean toolchain procedure](https://github.com/tipsy-kereru/chaldea/blob/v0.38.0/docs/install.md#6-lean-toolchain) (or the same section in the selected checkout) without a separate approval: latest release, digest checked, user home only. A read-only comparison only reports. A failed install blocks only DoD items that need Lean. |
| Optional integrations | For selected Mnemosyne verify the maintained graph's project scope and read-only query capability. Like Aside/Lightpanda, Slack and other integrations it is required only by project contract/DoD. |

Record purpose, actual path/version, needed capabilities/version, installation need and scope. Check harness `--help` and actual OS shell (Windows native installer: Git Bash, not WSL). Use [verify](../verify/SKILL.md) for required browser selection and capabilities. No unapproved Slack or external test sends.

Follow [context](../context/SKILL.md) for `memory_sources`, `recall` and storage. `off` skips automatic reads including handoffs. No setting grants installation or access. Static ai-memory MCP needs exact workspace **and** project; only a lifecycle-session bridge may omit both.

For ai-memory follow the [version-pinned installation procedure](https://github.com/tipsy-kereru/chaldea/blob/v0.38.0/docs/install.md#2-ai-memory-readiness-and-installation) or its selected-checkout equivalent. Assess server, scope, MCP, hook capability, capture policy, actual capture, doctor and closure separately. Global/home files require separate approval.

### ai-memory setup without a package-doc dependency

Portable skills do not bundle `docs/install.md`; the reference URL can be unavailable for an unpublished tag. Use these minimum rules directly and confirm the installed CLI's `--help`. Do not invent options when documentation is unavailable.

1. Inspect `command -v ai-memory`, `ai-memory --version` and authorized `ai-memory status --json` when present. Check MCP capability separately; a remote server may work without a local binary. Report scoped `memory_query` evidence only from actual permitted coordinator recall or an explicitly authorized probe. Never accept a handoff as a health check.
2. If a binary is needed and installation is approved, select a fixed official tag/platform asset from [upstream releases](https://github.com/akitaonrails/ai-memory/releases), read that tag's instructions, and verify its published SHA-256 before extraction/installation to the approved destination. Never use `latest`, a curl-to-shell pipeline, an unrelated `cargo install ai-memory`, or unapproved home/global package-manager settings. Reuse a healthy existing server; `init` creates data files, not a running server. Services/auth/providers/bootstrap/backfill need separate approval.
3. For the selected supported harness and explicit approved destinations, preview and apply use **different rules**:

```bash
# Preview target configuration; these CLI forms may still write data-directory logs.
ai-memory install-mcp --client <supported-client> --config-file <approved-mcp-config>
ai-memory install-hooks --agent <supported-agent> --config-file <approved-hook-config>
ai-memory install-instructions --target <approved-project-file> --no-skills --print
# ONLY after authorization for each exact change:
ai-memory install-mcp --client <supported-client> --config-file <approved-mcp-config> --apply
ai-memory install-hooks --agent <supported-agent> --config-file <approved-hook-config> --apply
ai-memory install-instructions --target <approved-project-file> --no-skills
```

`install-instructions` has **no `--apply` option**: omitting `--print` already writes the target, and omitting `--no-skills` also installs managed skills. Keep `--target` explicit to avoid auto-detecting/writing multiple files; preserve ai-memory/Chaldea/project blocks and third-party handlers. Separate approval is needed for ai-memory skills and their exact root. Read-only reviewers do not apply any form. Strict no-write inspection must avoid CLI log writes or use an approved isolated data/config directory.

4. Reload only the approved harness; record actual MCP recall separately from loaded hooks and capture. With authorized capture, inspect effective exclusions and `ai-memory doctor --workspace <exact-workspace> --project <exact-project> --json`; compare exact-session observations around permitted nonsecret work, not just aggregate growth. Exclusions are not comprehensive secret removal. At actual session termination only verify that exact session's summary/handoff; do not finalize each task or duplicate native closure. Use [context](../context/SKILL.md#recall-and-storage-points) for storage and handoff authority.

### Optional pstack companion

1. Inspect the selected harness's actual discovery roots and installed plugin inventory. Read the pstack skill files there, or its registered plugin manifest and files. A checkout, marketplace listing or matching skill name alone is not an installation. A standalone subset is installed even without `poteto-mode`. If installed, report path, source and version; use [update](../update/SKILL.md) for a dated, read-only comparison. If inventory is ambiguous, report unknown, not missing.
2. On a setup request, if pstack is absent, read `<project>/CHALDEA-INIT.md`, the project-local init report. A line `pstack: declined | <harness> | <date>` for the selected harness suppresses the offer until the user reopens it. If the report is missing, unreadable or has no matching decline, name the source, route, destination and shared impact, then ask once: **“Install pstack for this harness? It adds optional planning, debugging and verification helpers to Chaldea.”** Only an explicit yes authorizes that install; silence means neither yes nor decline. On an explicit no, append the dated line to that report (create it if absent) and cite it in `context_end`. Preserve existing content; do not follow a redirected path or overwrite an unrelated file. If the decision cannot be saved, say it may be asked again at a later init. Comparison-only requests never prompt or write.
3. On yes, guide and perform **one** approved route with the user. For Claude Code, Codex, OMP and other Agent Skills harnesses, check Node/npx and `npx skills --help`, then run `npx skills add backnotprop/pstack` interactively from the approved project. Recommend **all skills for the approved harness only**: `poteto-mode` uses every `principle-*` skill and most other helpers. Do not use `--all`: it selects every agent and skips confirmation. Alternatively choose standalone skills such as `bro`, `unslop` and `tdd` without the router. Confirm the actual selections and destination before applying. For a Claude Code plugin installation instead, verify the marketplace identity, use `/plugin marketplace add cursor/plugins` only if missing, then `/plugin install pstack@cursor-plugins` in the approved scope. Never accept a broader default or add Node, hooks, providers or global settings on that yes.
4. Read the installed `SKILL.md` files in the resolved root, including the router and its referenced helper files for a full install. Record the version from the installed plugin manifest or, for portable files without version metadata, the manifest at the exact source revision matched to the installed files. If that link cannot be established, record **installed, version unknown**; never substitute the current remote version. Record paths, version evidence and full/subset status in the init report; confirm actual harness discovery separately. `setup-pstack` configures model choices; it is optional and never runs automatically. An absent, declined, partial or failed companion does not block Chaldea.

### Harness and model policy

On a setup or upgrade request, after the installation is checked, read the project's [harness policy](../harness/SKILL.md#the-recorded-policy). If none is recorded and `<project>/CHALDEA-INIT.md` has no `harness: skipped` line, offer [harness](../harness/SKILL.md) once with three choices: answer its questions, use its recommended setting, or skip. An existing policy is shown, not re-asked. Comparison-only requests never prompt or write. A skipped or missing policy does not block initialization.

### Optional Deft MCP

[Deft](https://usedeft.dev/docs/mcp) is a free, read-only directory of third-party agent skills at `https://usedeft.dev/mcp`; it needs no account. Only [plan](../plan/SKILL.md#optional-deft-skill-research) uses it, on explicit request. It never affects readiness.

1. Present means the selected harness session already exposes a named tool from server `deft`, such as `mcp__deft__list_topics` in Claude Code or `mcp__deft_list_topics` in OMP. A config entry alone means registered, not present. Inspect the session's tool list only: do not call Deft, probe the network or read other profiles during init.
2. If present, the init report says `deft: present`. If not, the init report's entire Deft output is exactly this line, with no heading, status explanation, evidence, caveat or follow-up: “Optional: Deft MCP lets `chal:plan` search external skills when you ask; see the Deft setup reference in `chal:init`.” Never output setup commands, table rows or smoke tests in init. Do not ask a question, record a decline, register the server, edit client configuration or repeat the hint in the same task.

#### Deft setup reference

The user adds one `deft` entry at user scope for the harness they use. Chaldea gives these instructions; it does not run them. Each command adds or updates only `deft` and keeps other servers; when editing a file by hand, merge the entry rather than replacing the file. Exercised 2026-12-01 with the versions shown.

| Harness | Add at user scope | Registered check | Caveats |
|---|---|---|---|
| Claude Code 2.1.332 | `claude mcp add --transport http --scope user deft https://usedeft.dev/mcp` | `claude mcp get deft` shows `Connected` | Writes `~/.claude.json`. A profile with its own `CLAUDE_CONFIG_DIR` needs the same command run with that variable set. |
| Codex CLI 0.172.0 | `codex mcp add deft --url https://usedeft.dev/mcp` | `codex mcp get deft` | Writes `[mcp_servers.deft]` to `config.toml` under `CODEX_HOME` (default `~/.codex`); another `CODEX_HOME` is a separate profile. The command re-serializes the file and can drop comments: copy it first. |
| Antigravity CLI (agy) 1.5.20 | `agy mcp add --type http deft https://usedeft.dev/mcp` | `agy mcp list` | Writes `~/.gemini/config/mcp_config.json`; launches with another Gemini home (`agy acp --gemini-dir`) do not see it. Headless runs auto-deny MCP tools: approve in an interactive session, or allow one run with `--settings '{"permissions":{"allow":["mcp(deft/list_topics)"]}}'`. |
| OMP 19.4.0 | `/mcp add` in the TUI, or merge `"deft": {"type": "http", "url": "https://usedeft.dev/mcp"}` into `mcpServers` in `~/.omp/agent/mcp.json` | `/mcp list` | Run `/mcp reload` in open sessions. A named profile (`omp --profile <name>`) reads its own `~/.omp/profiles/<name>/agent/mcp.json`. |

Each profile, account home or launcher with a separate configuration directory needs its own entry. Smoke test in a new or reloaded session of that harness: ask the agent to call Deft `list_topics` with no arguments; topic slugs such as `accessibility` and `react` confirm the connection. Remove with `claude mcp remove deft -s user`, `codex mcp remove deft`, `agy mcp remove deft`, or by deleting the OMP entry. Upstream instructions: <https://usedeft.dev/docs/mcp>.

## 3. Prepare missing required tools

1. Read **official vendor instructions**. Fix platform/architecture, project-required version/integrity verification, approved destination, and change scope. Pin version/distribution identity rather than using `latest` or arbitrary blog commands; the one exception is elan and Lean, which follow the latest release under D022's procedure. Confirm actual CLI arguments with local help.
2. Prefer project-local or already approved toolchain management. Execute official approved installation within authorized paths rather than handing work back to the user. Do not default to `brew`, `mise`, administrator privileges, or global installation. Download-and-execute requires official approved source/version/integrity/scope.
3. If distribution, permission, network, or licensing is unavailable, record attempted methods and exact blockers; fabricate neither success nor fallback stubs. Continue independent preparation/optional integrations. Only dependent required DoD/work is BLOCKED.
4. After installation observe actual executable path/version/needed commands/capabilities. Separately confirm required connection with an approved read-only round trip. Do not bypass global authentication/host keys or inspect keys/tokens. Mark absent optional tools not applicable/unconfigured.

## 4. Pinned source and AGENTS initialization

Follow [update](../update/SKILL.md) for actual stable tags, numeric SemVer, and peeled-commit confirmation. The [0.38.0 installation reference](https://github.com/tipsy-kereru/chaldea/blob/v0.38.0/docs/install.md#0-version-pinned-installation-and-upgrades) is version-pinned documentation, **not evidence that v0.38.0 is published**. Approved local development source requires actual path/revision/dirty identity and must not be called a published release. Read selected source instructions, VERSION, catalog, manifests, and actual `install.sh --help`. Use an unused checkout; never reset a user's existing checkout.

**Portable:** Keep Git checks in the pinned checkout. For prebuilt installs (required for `--runtime-dir`), run `bash install.sh --help`, `--version` and all three steps below from the verified matching extracted archive root. For skills-only source builds use the built checkout. Keep identical project/target/skills-root:

```bash
bash install.sh --project <project> --target <agents-or-claude> --skills-dir <actual-skills-root> --check
bash install.sh --project <project> --target <agents-or-claude> --skills-dir <actual-skills-root>
bash install.sh --project <project> --target <agents-or-claude> --skills-dir <actual-skills-root> --check
```

Check is read-only: exit 0=match, 1=missing/drift (including migration), 2=input/conflict. The installer changes catalog-owned skills/bundled respond LICENSE and managed AGENTS content, plus the bounded approved migration above. Preserve bytes outside markers, authority/DoD, other markers, user files, matching-file bytes/mtimes, nonclobbering backups, transactional rollback, and locks interoperating with legacy/current installers at project and selected shared skill root. Never bypass unmanaged conflicts/symlinks/malformed markers by deleting, forcing, or inserting ownership. Record actual backups, cwd/exits, partial-failure recovery, and remaining differences.

**Optional runtime:** only with explicit destination approval, add `--runtime-dir ABS` to all three commands. Use an existing trusted absolute directory disjoint from source, project, skills and legacy roots, outside worker control. Require the matching verified platform package's `bin/chaldea-runtime` (`.exe` on Windows); check the installed executable and receipt per [update](../update/SKILL.md#portable). No PATH change, service or launch.

For ordinary OMP automatic handoff offer the [registered host procedure](https://github.com/tipsy-kereru/chaldea/blob/v0.38.0/docs/install.md#registering-a-workflow-host). Reuse the existing approved external policy, limits and state. Only with separate scope and model/limit confirmation prepare missing private inputs. Add `--workflow-host ABS` alongside `--runtime-dir` throughout; verify read-only discovery from a normal session. Never infer unattended permission.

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

If a new session is unavailable, say "files initialized and checked; actual harness loading unconfirmed." A binary alone means "installed; connection/round trip unconfirmed." Missing required tools/DoD/loading/reporting prevents full readiness. Missing ai-memory is a memory limitation rather than a coding blocker unless project DoD requires it; Mnemosyne remains optional. Record capture, recall and closure separately from CLI/server or MCP file presence.

Append to existing `context_end`: pre-change declaration or legacy/unrecorded status, actual metadata, selected target/comparison, installation/upgrade/skip reasons; source tag/revision/development status; project/harness/mode/skills-root; changes/post-change Chaldea declaration/backups/migration; per-tool necessity/path/version/install commands/cwd/exits/connections; ai-memory canonical scope, MCP recall, hook/capture, doctor and exact-session closure evidence or limits; discovery/loaded metadata; Testing/Risk/How to revert; unexecuted work/blockers/needed decisions. Apply [respond](../respond/SKILL.md). Initialization is not development/review/PR/merge completion.
