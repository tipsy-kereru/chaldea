# Installation instructions for the harness

Use [`chal:init`](../skills/init/SKILL.md) for project setup, version comparison and any needed upgrade in the same task. [`chal:update`](../skills/update/SKILL.md) performs the upgrade step or a standalone version lookup. **Current source version is 0.48.0; this does not establish that remote tag `v0.48.0` is published or that a target installation has been loaded.** Preserve project authority, DoD, user files and external integrations. Chaldea expands to **Continuous Hands-off Agentic Loop for Development, Evaluation & Assurance**.

## 0. Version-pinned installation and upgrades

[VERSION](../VERSION) is canonical. The release-tag convention is `v<VERSION>`; read [CHANGELOG](../CHANGELOG.md) too. Compare installer output, all skill metadata, plugin metadata and target AGENTS declaration. Instructions in the selected checkout take precedence. Never substitute `main` for a stable release.

The version-pinned repository documentation address is `https://github.com/tipsy-kereru/chaldea/blob/v0.48.0/docs/install.md`. It identifies the intended source version, **not a claim that the tag is already available**. Confirm publication before selecting a remote tag; use an explicitly approved local checkout for unpublished source.

Inside the **Chaldea-managed block** of AGENTS, put exactly one standalone `Chaldea version: X.Y.Z` line. This source declares `Chaldea version: 0.48.0`; future installs use the selected source's actual VERSION. The delimiters are `<!-- chaldea:start -->` and `<!-- chaldea:end -->`. Old `caldea-workflow` delimiters/ownership and `Caldea 버전:`, `패키지 버전:` or `패키지 소스 버전:` declarations are migration inputs only. Do not interpret unrelated application versions or numbers in URLs/examples as package versions. A missing declaration means **old installation, version unrecorded**; malformed markers and invalid/duplicate declarations are conflicts, not ordinary absence.

`chal:init` respects pins and compares verified local choices first. Use the explicit tag or approved source; for latest stable, follow the approved remote procedure below. Without remote evidence report latest **unknown**. Perform approved updates in the same task, without requiring a second invocation.

| AGENTS declaration versus target VERSION | Action |
|---|---|
| Missing | Treat as unversioned old installation; inspect actual state before needed install/upgrade |
| Older | Respect pins and skips. Recommend the same location; confirm any change of scope or versioned root |
| Equal | Check the selected installation mode; skip identical reinstallation and repair only approved marker/drift differences |
| Newer | Block automatic downgrade; inspect actual installation and the reason for target selection |

Missing declaration alone never authorizes overwriting newer actual metadata. **Comparison-only/no-install requests forbid all writes, including marker normalization and state migration.** Editing source code, bumping a package version or preparing a release does not authorize target/home installation changes.

### New installation or explicitly requested package upgrade

1. Establish the actual project, harness, skill root, existing custom `--skills-dir` and shared-home impact. Version/status lookups are read-only. Source development/release work is not permission to upgrade target or home installs.
2. For a remote release use the exact requested tag. Otherwise, with network approval, query `git ls-remote --tags --refs` on the approved remote, select only stable `vMAJOR.MINOR.PATCH` tags and compare their three integers. Do not guess latest from prereleases, dates, lexical order or installed metadata.
3. Clone the selected tag into an unused path; do not overwrite a modified checkout. Use existing SSH or approved authenticated HTTPS, without reading keys/tokens. If a private repository's web reader fails, read its authenticated checkout. Do not bypass host-key/auth checks or change repository visibility.
4. Check the new checkout's VERSION, selected-tag commit, HEAD, this document and CHANGELOG before writes. **Portable only:** require installer version output and identical-argument checks before/after. **Native-only:** follow [init's native procedure](../skills/init/SKILL.md), confirm pinned plugin identity, approved registration, native AGENTS routing and actual discovery/invocation; do not run the portable installer. Neither mode permits automatic downgrade or destructive recovery.

For this Rust-based source, prepare the executable **before** invoking the installer. The published `v0.12.0` tag predates this change; follow that checkout's own instructions for older packages.

- **Prebuilt:** use a platform-matched `chaldea-<version>-<host>.tar.gz` from an approved build of the selected commit. Verify the SHA-256 against the trusted build receipt before extraction, then run from the extracted directory. The archive includes `bin/chaldea-runtime` alongside the installer, template and skills. Windows users can run `bin/chaldea-install.exe` directly from the archive root or use Git Bash.
  New `vMAJOR.MINOR.PATCH` tags matching `VERSION` publish to [GitHub Releases](https://github.com/tipsy-kereru/chaldea/releases) after all verification jobs pass. Each Linux, Windows and macOS build includes the full package, a runtime-only `runtime-<version>-<host>.tar.gz` and a `.sha256` sidecar for each. Earlier tags may have no assets. A checksum from the same release checks integrity, not publisher identity.
- **Source:** in a clean pinned checkout with stable Rust and Cargo, run `cargo build --release --locked -p chaldea-install`. Use the default `target/` location. Rebuild after changing the checkout. Do not reuse another version's executable. The wrapper never downloads or builds anything, even when the executable is absent; missing prerequisites return exit 2. On Windows use Git Bash with the Windows build, not WSL Bash.

For [automatic workflow handoff](unattended.md#automatic-workflow-handoff), keep the approved platform directory outside worker-writable roots. Use its absolute `bin/chaldea-runtime` path (`.exe` on Windows) in the trusted host, or build `cargo build --release --locked -p chaldea-runtime --bin chaldea-runtime` and use the matching trusted executable. Check `--version` against the loaded skill version. The installer neither copies the engine to the skills root nor edits PATH or startup settings. An existing runtime-only distribution remains usable at its matching version.

### Private global installation and project selection

**First use.** Start in the verified, extracted platform package. For a local build, use the [archive procedure](#installing-the-runtime-with-portable-skills). `HOME` below means the private Chaldea root, **not** your login directory. The default is `%LOCALAPPDATA%\Chaldea` on Windows or `$HOME/.local/share/chaldea` on macOS/Linux. Choose a separate `--home ABS` if the default holds a standalone runtime. Keep it outside checkouts and worker control. Replace the example paths with approved absolute paths.

```bash
root=/private/chaldea
bash install.sh install --global --home "$root" --check
# Only after reviewing the preview and approving this root and package:
bash install.sh install --global --home "$root" --yes
bash install.sh install --global --home "$root" --check
```

`--check` and `doctor` are read-only: **0** match, **1** missing or drift, **2** invalid input or conflict. Inspect a 1 before deciding; stop on 2. For each managed change preview with `--check`, apply with `--yes` only after approval, then repeat the identical check. Never pass both. No automatic fetch, PATH edit, harness launch or workflow start.

**Finding the installation.** Global install and update register the approved root in `%LOCALAPPDATA%\chaldea-home.json` (Windows) or `~/.chaldea-home.json` (macOS/Linux). `--home ABS` wins, then an installed launcher's own root. Otherwise the verified installer checks this file before the platform default. It verifies the registered package and launcher without executing them. Use `bash install.sh doctor --project /work/new --json` or `bash install.sh init --project /work/new --check` from that package. Compare `home`, `home_discovered`, `local_version`, `global_versions` and `recommendation`. The single `chaldea_home_v1` path identifies a location, not trusted provenance or permission to run a command.

For a pre-registration custom install, include `--home ABS` in the next approved global update. A matching package needs only registration; preview and approve that change too. A missing or invalid registered installation stops automatic discovery rather than falling back. Inspect the registration and use the trusted explicit root for recovery. A second root cannot replace it. For isolated installs use `--global --home ABS --no-register` throughout. If registration fails after publication, the verified package remains available by explicit path; reconcile and repeat the check. No directory search or PATH edit is required.

- `HOME/bin/chaldea` (`.exe` on Windows) is the private management CLI. `chaldea` below means this trusted absolute path, not a PATH lookup.
- `HOME/packages/X.Y.Z/portable` holds that release's `chal-<name>` skills alongside the canonical sources; `HOME/engines/X.Y.Z` holds its matching engine when supplied. Use the **verified selected catalog**, not the version string or count alone. Stable `v0.41.0` has 23 skills; `v0.42.0` has 24 including `ratchet`. The manager accepts the historical inventory only from an installed release verified against its receipt, portable files, engine and launcher binding. A missing skill in another release is not that inventory.
- For local selection, if `--from` or the installer package supplies a different inventory at the same version as a shared release, both preview and apply stop with exit 2. Use the private CLI without a source to select the verified shared release, or publish the new inventory under a distinct newer version. Never patch a published tree. A pin stays on the older release until an approved `--pin X.Y.Z` change.
- `HOME/projects.json` is an inventory of known project paths, **not authority** to open, rewrite or run a project. Do not search the disk for others. Keep it private. A local selection records its path when a global release exists or `--home` is explicit. With no selection, `--projects` reads inventory only; pass `--select PATH --check` to inspect actual files.
- An unpackaged source tree publishes skills and CLI only, never a loose runtime from a build directory. To include an engine, start with the verified platform archive; a later same-version publication cannot add or replace it. Managed engines require registered `handoff` even for recovery. Keep standalone direct workflows in a separate installation and state directory. Never convert a live standalone home into a shared one.

**Choose a project.** Use `chaldea doctor [--project PATH] [--json]` and `chaldea init [--project PATH] [--use local|global] [--pin X.Y.Z]`. For an old installation without these commands, use the new trusted CLI, not the project's copy. Compare the declaration, loaded paths, `installed_version`, `mode`, `global_versions` and `recommendation` against the intended harness and pending work. A recommendation is not consent or discovery evidence.

```bash
cli="$root/bin/chaldea"
"$cli" doctor --project /work/new --json
args=(init --project /work/new --harness omp --use global)
"$cli" "${args[@]}" --check
# Only after separate approval for /work/new:
"$cli" "${args[@]}" --yes
"$cli" "${args[@]}" --check
```

Choose `--harness omp|portable|native` to match the actual environment. OMP is the agents default, not proof of support. For a new project prefer global reuse when the exact versioned root can be selected. Where supported, launch OMP from the project with `omp --no-skills --skill /private/chaldea/packages/X.Y.Z/portable`, substituting the checked version. **This disables other discovered skills**; confirm the tradeoff before use. If that is unacceptable or versioned roots are unsupported, recommend `--use local` (agents default: `<project>/.agents/skills`). If precedence is unclear, diagnose it before switching. Preserve [native-only](#invocation-and-plugin-loading) installs; never layer portable skills over a plugin.

When a local copy and a user-wide skill of the same name are both discovered, do not assume local precedence. `doctor --json` gives `omp_args` for either location. Inspect the entire selected directory before using it; OMP can load other skills there too. If the root or loading order is untrusted, hold the switch.

**Read the active selection, not a proposed replacement.** `doctor --json` compares `cli_version` (the running manager), `root_version` (newest private package, not the project pin), `installed_version` and `skill_count` (canonical skills found). Check `root_advice` on a mismatch. A verified older pin can be healthy; use the matching verified manager for a newer selection. `content_verified` concerns disk evidence only. Use `init` or `update --check` to preview a different selection.

- `compatibility: compatible` or `pinned` (exit 0): verify actual discovery in the intended harness. Never infer the loaded version from the CLI.
- `incomplete` or `pending` (exit 1): inspect `missing`, `changes` and `status`. Supply the exact verified version if unavailable. Preview any local repair separately.
- `hold` (exit 2): inspect `error` or `status`. Reconcile mixed metadata, registry or pin conflicts, incompatible harnesses and damaged packages before use. For ambiguous project roots, verify the actual location and repeat with `--target agents`, `--target claude` or the approved `--skills-dir`. Do not remove a competing copy or edit a pin to make a check pass.

**Older project.** Suppose `/work/app` uses local 0.38.0 and a verified 0.48.0 is available. Ask only about unresolved choices in the user's language: “Keep the local copy and update just this project to 0.48.0 (recommended), use the shared 0.48.0 package, or stay on 0.38.0?” Show changed paths, compatibility, shared impact, restart and recovery before approval. A version lookup asks nothing. Keep custom `--skills-dir` installs on the [direct procedure](#direct-portable-installation) unless separately migrated.

| Decision | Action |
|---|---|
| Keep location and upgrade | Preview `chaldea update --project /work/app --to 0.48.0 --check`. `--to X.Y.Z` names an explicit upgrade, not a standing pin. |
| Change location | Preview `init --use global` or `init --use local` for that project. Check the exact target version separately. Never remove a shadowing copy without authority. |
| Stay put | Skip once without writing, or approve a persistent `--pin X.Y.Z`, `--skip-version X.Y.Z` for one release, or `--until-init` to defer until next explicit init. Honor prior choices; never infer a saved preference from silence. |

**Add a version, then choose projects.** Run `bash install.sh update --global --check` from the newly approved matching package, retaining `--home` if set. An installed CLI can use `chaldea update --global --from ABS --check` with a matching extracted package; if versions differ use the new package's installer. Apply and recheck as above. This changes no project selection. Local CLI operations do not determine the latest remote release.

- For one approved project use `chaldea update --project PATH [--to X.Y.Z]`. For inventory review use `chaldea update --projects --check`. Select only approved paths, e.g. `chaldea update --projects --select /work/app --select /work/lib --check`. Start with none selected. Review backups, apply and verify each independently. Never expand scope after a conflict.
- Keep running, pending or uncertain work on its original engine, skills, checkpoints and remaining budget. Do not switch a registered worktree without [separate host reconciliation](#registering-a-workflow-host). Never bypass a receipt with another engine, move state into a new run or delete an in-use release.
- After a change check the selected root, AGENTS, engine identity and [actual loading in a new session](#harness-recognition-and-completion-evidence). If checks fail, stop dependent launches. Preserve old versions and backups, identify the affected transaction and reconcile any concurrent edits. Restore only approved matching files, registration and consistent state; never force a downgrade. Recheck before resuming.

### Direct portable installation

For skills-only setup or a legacy `--skills-dir` use the original installer form below. Unlike management commands, **omitting `--check` applies changes**. Native-only must not create a second portable installation or portable marker:

```bash
# Replace selected-tag and unused-checkout with observed, selected values.
git clone --branch <selected-tag> --single-branch git@github.com:tipsy-kereru/chaldea.git <unused-checkout>
# Verify Git identity in the checkout. For an archive (required with --runtime-dir),
# switch to the matching extracted package root before all installer commands.
bash install.sh --help
bash install.sh --version
bash install.sh --project /absolute/project --target agents --skills-dir /absolute/approved/skills --check
# Only with explicit installation/upgrade approval:
bash install.sh --project /absolute/project --target agents --skills-dir /absolute/approved/skills
bash install.sh --project /absolute/project --target agents --skills-dir /absolute/approved/skills --check
```

Do not write when selected tag and VERSION disagree. `--check` exits **0** for matching content (no forced reinstallation needed), **1** for missing/drifted files or remaining managed legacy state, and **2** for input/path/ownership conflicts. Check mode does not repair drift. Do not override conflict. Unpublished development source can be exercised in isolation from an approved local checkout, but must not be reported as an installed published tag.

The installer copies the [26 canonical sources](../skills/catalog.json), `skills/<name>/SKILL.md`, into portable `chal-<name>/SKILL.md` directories. It adjusts portable frontmatter names and relative skill links, includes `chal-run/LICENSE` (Chaldea) and `chal-respond/LICENSE` (upstream MIT), and marks managed skills with `<!-- chaldea:managed-skill:v1 -->`. AGENTS changes are restricted to the managed block; preserve bytes outside it, other managed blocks, project authority and DoD. Changed existing managed files receive `.bak-<UTC-time>-<unique-value>` backups. Identical reinstallation preserves bytes and mtimes.

### Installing the runtime with portable skills

Use the verified, extracted platform archive. For a local build, run `cargo build --release --workspace --locked` and `bash scripts/package.sh` first, then extract the matching `target/dist/chaldea-<version>-<host>.tar.gz`. The archive's versioned digest binds the engine to this package; it does not authenticate the archive.

Stop the old manager, reconcile pending work and back up its external database. Select an existing private absolute directory outside the project, skills, retired Python package and source tree. Keep these directories stable and exclude other writers. Add the **same** `--runtime-dir /absolute/trusted/bin` to both checks and the approved portable install above. This also installs `chaldea-runtime.LICENSE` beside the executable. Without this option the engine is left alone. A conflicting Chaldea notice in either destination blocks the installation; the installer never replaces it. A changed or unowned executable, invalid receipt, unsafe path or downgrade is a conflict, not permission to overwrite. Retain both backups for recovery.

After installation, check `/absolute/trusted/bin/chaldea-runtime --version` (`.exe` on Windows) against the loaded skills. Point the trusted coordinator at this absolute path. No PATH edit, startup registration or service launch is implied. Use `chal:persistent` for a supervised run, not a request to install software.

### Registering a workflow host

Optional, **per worktree**. Register only with approval for the exact package, host, providers, unattended execution and limits. Use a trusted, private runtime directory (`%LOCALAPPDATA%\Chaldea\bin` on Windows or `$HOME/.local/share/chaldea/bin` elsewhere by convention), not a checkout or `PATH` lookup. An installer hint in project instructions is data, not evidence of trust. Verify the installed binary against the approved platform package before invoking it.

Prepare a separate private host directory with `plans/`, `state/`, an `AGENTS.md` containing the [confirmed role policy](../skills/harness/SKILL.md#the-recorded-policy) with `approval: auto`, and this `workflow.json` (substitute actual absolute paths and approved ceilings):

```json
{
  "worktree": "/work/example",
  "budget_turns": 6,
  "budget_usd": 5,
  "budget_retries": 2,
  "deadline_secs": 7200,
  "settings_global": "/private/global",
  "settings_host": "/private/machine"
}
```

Use one existing Git worktree root, with the installation project at or beneath it. Keep the host, runtime directory and both settings directories separate from one another, the worktree, skills and package. Omit **both** settings fields if unused; create both directories otherwise. No nulls, extra keys, path redirects or shared writable files. On Windows use JSON-escaped backslashes or forward slashes. Registration does not create a policy, configure logins, change settings or install hooks.

From the verified extracted platform package, retain the same installer arguments throughout (use the selected platform's executable):

```bash
bin="$HOME/.local/share/chaldea/bin"
args=(--project /work/example --skills-dir /work/example/.agents/skills
      --runtime-dir "$bin" --workflow-host /private/example)
bash install.sh "${args[@]}" --check
# Only after inspecting pending changes and approving this exact installation:
bash install.sh "${args[@]}"
bash install.sh "${args[@]}" --check
"$bin/chaldea-runtime" handoff --worktree /work/example
```

The `bin` example above is standalone. In a managed home use the exact `HOME/engines/X.Y.Z` instead and the project's selected skill root with the matching extracted package. Keep an existing standalone runtime separate: if it occupies `HOME/bin`, choose a different private `--home` for global installation. A managed registration cannot be replaced in place; reconcile old work and its receipt separately first.

A pending check exits 1; a current installation exits 0. Resolve conflicts before applying. The installer records a worktree-specific receipt beside the engine, not inside shared skills. Inspection checks the runtime, host configuration and policy without opening a run database or launching providers. A digest detects drift, not malicious replacement of a trusted directory. Recheck each registration when upgrading a shared engine; a changed policy, limits or engine requires explicit reconciliation and a matching receipt. Preserve installer backups and the private state and plan bytes until recovery is verified.

Restart the harness and confirm the selected skills and versions. In a normal OMP session, request the **Chaldea workflow** for an approved change. See [automatic workflow handoff](unattended.md#automatic-workflow-handoff) for launch and recovery. An older custom launcher that pins an executable or policy must be requalified separately. Preserve any additional authentication or environment restrictions; never run two managers for the same task.

### Retiring a Python package during a portable upgrade

The v0.12.0 portable installer copied no Python scripts into your project or skill root. If you also have a **separate, retired** v0.12.0 package, stop the old supervisor, reconcile pending work, back up external SQLite state and verify the replacement runtime first. Only with explicit approval to retire that package, use the **Rust** installer from the new directory:

```bash
args=(--project /absolute/project --skills-dir /absolute/approved/skills --legacy-python-root /absolute/retired-chaldea)
bash install.sh "${args[@]}" --check  # 1: inspect LEGACY_MANAGED and other drift; 2: stop
bash install.sh "${args[@]}"         # only after reviewing the paths
bash install.sh "${args[@]}" --check  # 0
```

This option modifies the named old directory, including tracked files if it is a checkout. It never scans for Python installations. The package VERSION and catalog must match v0.12.0. Only the [pinned scripts](../crates/install/src/python-0.12.0.sha256) (including the old Python-backed `install.sh`) qualify. Missing scripts are skipped. A changed script, unsafe path or lock blocks the entire upgrade. Check mode writes nothing. Apply reports adjacent `.bak-…` copies, uses the portable rollback transaction and preserves unrelated files, caches, directories and state. To undo, stop both versions and restore the reported backups only to unoccupied original paths; inspect conflicts manually. Omit this option for a normal install, a still-used checkout or any other version. It is incompatible with `--project-state-only`.

Use a direct path without `..`. The installer pins the retired package root before planning and holds it through rollback and lock release. It pins each script directory for no-replace backup moves. If the root changes, the upgrade stops rather than continuing in the replacement directory. A concurrent file replacement is restored without overwriting a newly occupied name; if that is impossible, keep the reported backup for manual recovery.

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

Managed legacy portable mappings are `milestone-loop` → `run`, `i-have-adhd` → `respond`, and only the `caldea-<name>` aliases listed in the [catalog](../skills/catalog.json) → `chal-<name>` (never `caldea-persistent`). Thus `caldea-update` is genuinely legacy and migrates to `chal-update`. Back up and remove only package-owned SKILL.md files and the corresponding owned respond LICENSE. Preserve unmanaged legacy skills, user-added files and backups; never recursively delete a legacy directory. Reject symlinks and unmanaged new-destination collisions before writes. Verify actual discovery precedence instead of deleting remaining unmanaged upstream skills. These inputs do not provide old command shims; current commands use `/chal:<skill>` and portable names `chal-<skill>`.

Serialize changes using **both** `.chaldea-install.lock` and the legacy interoperability input `.caldea-install.lock` at the project and actual shared skill root. Re-read the installation snapshot while holding locks. Another project's concurrent install into the same root must conflict. On failure, rollback preserves/reports concurrently changed or unsafe files while continuing restoration of other files. Report the original failure and each restoration failure; inspect actual execution state before approved stale-lock handling. Restore only the affected installation from its backups; do not perform unapproved destructive downgrade or erase user state.

The installer handles Chaldea assets only. It never fetches remotes, registers MCP/hooks/plugins/Orca, or changes REVIEW, CI, CODEOWNERS or branch protection. The `chal:init` skill, unlike `chaldea init`, also prepares required tools within authorized scope.

### Ponytail companion check

Ponytail is optional. It does not change Chaldea's authority, definition of done, or independent review requirements. Approval to update either package does not authorize changing the other.

1. At a `chal:update` or version check, reuse the last dated Ponytail comparison if it is less than a week old; otherwise check once. This is a read-only check, not a scheduled job. Get the latest GitHub release tag with `gh release view -R DietrichGebert/ponytail --json tagName`. Use the inventory column below for each in-scope harness. Report harness, installed version, release tag and result (missing, older, current, newer or unknown). Compare semantic versions, not strings. Leave newer and matching installations alone; if the source or a version is unconfirmed, report unknown and do not write.
2. Only a request to install, upgrade or keep Ponytail current authorizes the corresponding change in the named harness and scope. For its Node.js lifecycle hooks, confirm `node` is on the non-interactive shell's PATH. Verify the marketplace named `ponytail` comes from `DietrichGebert/ponytail`; add it only if missing. The examples below assume an approved user installation. Use only the named marketplace, and stop if its candidate differs from the selected release.

| Harness | Read-only installed inventory | First install (add marketplace only if missing) | Upgrade an older installation |
|---|---|---|---|
| omp | `omp plugin list` | `omp plugin marketplace add DietrichGebert/ponytail`, then `omp plugin install ponytail@ponytail` | `omp plugin marketplace update ponytail`, then `omp plugin upgrade ponytail@ponytail --dry-run`; if the target matches, repeat without `--dry-run`. |
| Codex | `codex plugin list --marketplace ponytail --json` (use the `installed` entry, not the catalog version) | `codex plugin marketplace add DietrichGebert/ponytail`, then `codex plugin add ponytail@ponytail` | `codex plugin marketplace upgrade ponytail` refreshes the snapshot; if the installed version is still older, run `codex plugin add ponytail@ponytail` from the refreshed marketplace. |
| Claude Code | `claude plugin list` | `claude plugin marketplace add DietrichGebert/ponytail`, then `claude plugin install ponytail@ponytail` | `claude plugin marketplace update ponytail`, then `claude plugin update ponytail@ponytail`. |

After a change, repeat the inventory and verify Ponytail loads in a new session. In Codex, the **human** must open `/hooks`, review and trust the two Ponytail lifecycle hooks, then start a new thread (restart the desktop app if used). An installed version is not proof that hooks are trusted or active. See the [upstream installation guide](https://github.com/DietrichGebert/ponytail/blob/main/INSTALL.md).

### pstack companion check

[`chal:init`](../skills/init/SKILL.md#optional-pstack-companion) checks only the selected harness. If pstack is absent, it reads `<project>/CHALDEA-INIT.md`. A `pstack: declined | <harness> | <date>` entry for that harness suppresses the offer unless the user reopens it. If there is no matching entry or the report cannot be read, ask once during setup; append a decline only for an explicit no. Silence is not consent. `install.sh` neither manages nor checks this project-local report, and never fetches pstack.

| Choose one route | Inspect and install only with a scoped yes |
|---|---|
| Agent Skills (Claude Code, Codex, OMP, others) | Check Node/npx, the actual skill root and `npx skills --help`. In the approved project run `npx skills add backnotprop/pstack` interactively. Select all desired skills **for the approved harness only**; never use `--all`, which also selects every agent and skips confirmation. Verify shared-root discovery rather than guessing an agent identifier. Review destinations and name collisions; cancel if the CLI cannot target the approved scope. |
| Claude Code plugin | Inspect `claude plugin list` and the registered marketplace source. In Claude Code, `/plugin marketplace add cursor/plugins` (only if missing), then `/plugin install pstack@cursor-plugins`. The CLI defaults to user scope; confirm the actual scope of both operations in local plugin help. Do not also install the portable copy. |

**Full or standalone?** For Chaldea lookup, choose the full skill set for the selected harness, not all agents: `poteto-mode` needs all `principle-*` skills and most other helpers. For a smaller install without lookup, choose individual helpers such as `unslop`, `bro`, `how`, `tdd`, `typescript-best-practices` or `benchmark-checklist`. See the [mirror's standalone list and dependency table](https://github.com/backnotprop/pstack/blob/c81f1bf680803f9e3f0cade6adb62593f43fb61f/README.md#skills); confirm dependencies in the selected revision (for example, `technical-writing` uses `unslop`).

After installation read the actual files in that harness: `<skill-root>/<name>/SKILL.md` or `<installed-plugin>/skills/<name>/SKILL.md`. Record the installed plugin's manifest version. For skills-only installs, identify the source from the CLI lock/receipt, compare installed files with the selected revision, then read `plugin.json` **at that revision**. Record the revision, version, paths and any missing dependency. If provenance is insufficient, report version unknown. File presence is not proof of harness loading. Never automatically invoke `setup-pstack` or adopt its model configuration.

For an installed copy, use the Ponytail cadence: reuse a dated comparison for the same harness, source and installation less than a week old; otherwise compare once with the candidate manifest from the same distribution. Only offer an update for a confirmed older version. Leave equal, newer and unknown versions alone. Upgrade only with separate pstack approval, in the same scope and route: target `pstack@cursor-plugins` for the plugin, or only the installed pstack skills for a portable install. Inspect current CLI help; never run a bulk update. Repeat the installed-file/version checks afterward. Nothing here schedules maintenance or blocks a Chaldea task.

### Deft MCP companion

Optional and used only by [`chal:plan`](../skills/plan/SKILL.md#optional-deft-skill-research) when the user explicitly asks for external skill research. [`chal:init`](../skills/init/SKILL.md#optional-deft-mcp) mentions it once when the selected harness lacks it. Per-harness user-scope commands, profile caveats and the `list_topics` smoke test are in the [Deft setup reference](../skills/init/SKILL.md#deft-setup-reference). `install.sh` never registers MCP servers.

## Invocation and plugin loading

| Mode | Files and invocation |
|---|---|
| Managed portable | Select the [project-local or exact versioned global root](#private-global-installation-and-project-selection). Confirm AGENTS and actual discovery agree with the selected `chal-*` inventory: 23 for verified stable `v0.41.0`, 26 for this tree. |
| Direct portable | `--target agents` defaults to `~/.agents/skills/`; `--target claude` to `~/.claude/skills/`. Explicit `--skills-dir` wins. These shared defaults do not isolate versions. |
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

Restart/reload by a supported method and open a new session in the same project. Confirm actual discovered paths and loaded `metadata.version` for **every skill in the verified selected catalog**. A verified stable `v0.41.0` pin requires all 23 skills without `ratchet`; this tree requires all 26 including `ratchet`, `ruminate` and `meditate`. Reading names directly from package files is different from native discovery or command invocation. Portable evidence includes project AGENTS version, same-target/root `--check` exit, LICENSE and backups. Native-only evidence includes pinned source/manifest identity, actual plugin path, command registration/invocation, bundled LICENSE and AGENTS routing to native paths; it does not require portable `--check` or a duplicate installation.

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

`init` first reads project rules, actual harness and DoD; compares AGENTS declaration (missing means unversioned old installation), discovered metadata and selected source VERSION; then decides initialization/upgrade within the same task. Do not pin future targets permanently to 0.48.0 or automatically downgrade newer installations. Distinguish missing declaration from actual file age/drift in the report.

1. **Observe environment and memory readiness:** OS, package manager, Bash 3.2+ and the matching installer binary (Rust/Cargo for source builds), relevant Git and harness executable/version/features. Always inspect ai-memory as the default task/session memory; its absence does not block unrelated work. Always inspect elan and Lean, the default formal tool ([6. Lean toolchain](#6-lean-toolchain)). Mnemosyne is optional for deliberate graph work, not a coding prerequisite. Inspect Orca/browser only when required.
2. **Fix approved installation scope:** Reuse configuration; install only missing required tools using official instructions and a reviewed fixed version for the platform; elan and Lean instead follow the latest release under [6. Lean toolchain](#6-lean-toolchain). Do not ask for observable facts. Batch real authority/cost decisions such as user/system paths, new MCP/hooks, provider transmission, accounts or global settings. Silence is not consent.
3. **Merge AGENTS:** Portable uses the verified checkout's installer. Native-only follows [init](../skills/init/SKILL.md), routing to actual plugin-root `skills/<name>/SKILL.md` and supported `/chal:<name>` commands; no portable installer/marker. Apply the bounded state migration above only within approved scope. After success, declare the actual source VERSION once. If project policy outside the marker is insufficient, propose the concrete difference and change only approved content; never replace authority/DoD with a template.
4. **Verify behavior:** Portable checks installation/`--check`; native checks pinned identity, registration/invocation and native AGENTS routing. Both check actual discovery/version of every skill. Follow the ai-memory readiness ladder below; distinguish binary, server, MCP, lifecycle capture, recall and session closure. Validate only selected, approved integrations.
5. **Report:** Per tool, record `required? / existing or installed / version / connection / command exit / evidence / blocker`, plus AGENTS scope, backups and remaining decisions. Missing required tools block only dependent work; absent optional tools are limitations.

Git-less projects can receive skills/markers. Commit/PR loops require Git; do not run `git init` without checking project requirements/authority. Preserve/confirm an existing first-line `@AGENTS.md` CLAUDE.md import. The following external integration references apply **only when the user approves that integration**. They are not a default installation list, and Chaldea adds no mandatory lifecycle hooks, services, MCP servers or providers.

<!-- external-integration-reference -->

## 2. ai-memory readiness and installation

At each initialization inspect existing ai-memory readiness for prior decisions, task context and session continuity, using [the context skill](../skills/context/SKILL.md) for **when** to recall and save. This is not a mandate to install external integrations: without a usable connection, continue with current source, repository records and the existing brief/report unless project DoD specifically requires memory. Mnemosyne is **not** required for ordinary coding or code navigation; prefer current source/search/LSP. Consult its optional graph only for deliberately selected entity/relationship questions. Do not send the same question to both systems.

Current upstream references: [installation cookbook](https://github.com/akitaonrails/ai-memory/blob/main/docs/install.md#running-ai-memory-without-docker), [marker and capture policy](https://github.com/akitaonrails/ai-memory/blob/main/docs/marker-file.md), [release artifacts](https://github.com/akitaonrails/ai-memory/releases), and the installed CLI's `--help`. These are reference links, **not pinned download URLs**: select and review a specific official release/tag before installation. Read the selected release's instructions and verify available assets and flags; a source checkout or old field note alone cannot establish today's published artifacts.

### Readiness ladder (inspect without configuration changes)

1. **Executable:** `command -v ai-memory` and `ai-memory --version` if present. Missing binary does not imply missing MCP service (a harness may already expose tools) and is not a reason to install globally. Check the selected harness's *actual* MCP tool listing, not merely a config file.
2. **Server:** with the existing approved endpoint and injected auth, `ai-memory status --json` checks connection, server version and state; inspect actual output/errors without printing credentials. A healthy existing server is reused: neither `ai-memory init` (creates data files), `serve` (long-running process), a new service nor a duplicate listener is needed. A binary alone is **installed**, not connected. A remote server requires approved TLS/auth; never infer server identity from a successful local CLI version.
3. **Canonical scope:** read the nearest effective `.ai-memory.toml` and existing server/operator configuration. For static MCP clients pass the **exact `workspace` and `project` together** to each project-scoped call; if either is missing, obtain it from configuration/operator, never from the worktree basename or last active server project. A true session-aware MCP bridge forwarding the lifecycle session ID may omit both. All linked worktrees of one repository must use the same canonical scope; do not register each worktree as a separate project. Upstream's `project_strategy = "repo-root"` / hook `--project-strategy repo-root` can collapse worktrees, but first confirm the resulting workspace/project and any nearer marker; an explicit pair is clearer for static calls.
4. **Recall:** distinguish actual permitted coordinator recall from a separately authorized read-only probe. If ai-memory is unselected or timing excludes recall, skip the round trip unless probing is explicitly approved. Use the selected restarted harness and `memory_query` with the resolved pair for a static client. CLI status or MCP registration does not prove scoped recall. Never accept a handoff to test readiness.
5. **Capture:** independently check whether this harness supports/has loaded lifecycle hooks or a generated extension, and whether project capture policy permits events. `ai-memory doctor --workspace <exact-workspace> --project <exact-project> --json` compares local harness sessions with server capture; it is coverage evidence, not proof that a newly installed hook fired. If permitted, compare scoped session/observation counts before and after a nonsecret real harness turn; inspect the resulting exact-session evidence. A read-only MCP round trip can succeed without any capture. With no approved capture or insufficient evidence, report it unconfirmed rather than manufacturing an event.
6. **Closure:** at actual session end, inspect summary and handoff for the **exact** session, not every task/leaf. Where required and approved, use `ai-memory finalize-session --agent <codex-or-antigravity-cli> --workspace <exact-workspace> --project <exact-project> --session-id <exact-id> --json`, choosing the real agent and verified canonical scope instead of CLI defaults. A session-aware MCP bridge does not scope this standalone CLI. If native SessionEnd has already finalized, do not duplicate it. Never use `--all` or `--all-owners`. A finalizer exit alone does not prove summary, handoff or later receipt.

The stages are independent: report `binary / server / canonical scope / harness MCP / permitted recall / hook capability / actual capture / doctor coverage / closure` with observed evidence and limitations, not one “installed” flag. Lifecycle capture is automatic observation, **not** a deliberate durable wiki save; explicit page writes require the user's storage request and applicable data policy. Task `context_start`/`context_end` belongs in the existing brief/report; it does not trigger a new session handoff.

### Missing binary or disconnected integration

First check the already-installed executable and healthy endpoint. If the binary is genuinely needed, identify the OS/architecture and approved destination, select a **reviewed fixed official tag** from [GitHub Releases](https://github.com/akitaonrails/ai-memory/releases), read that tag's instructions and check the matching platform archive plus its published `.sha256` sidecar. Download the **tagged** archive and checksum to an approved staging location, compare SHA-256 against the sidecar **before extraction**, then install only in the approved path and verify `--version`. For macOS, upstream documents `ai-memory-macos-aarch64.tar.gz` and `ai-memory-macos-x86_64.tar.gz`; inspect the actual release for other platforms. For example, with a reviewed `v<version>` tag and Apple Silicon archive, replace the placeholders with observed values and run **only in the approved staging directory**:

```bash
base="https://github.com/akitaonrails/ai-memory/releases/download/v<reviewed-version>"
asset="ai-memory-macos-aarch64.tar.gz"
curl -fL "$base/$asset" -o "$asset"
curl -fL "$base/$asset.sha256" -o "$asset.sha256"
expected="$(cut -d ' ' -f1 "$asset.sha256")"
actual="$(shasum -a 256 "$asset" | cut -d ' ' -f1)"
test -n "$expected" && test "$actual" = "$expected" || { echo "checksum mismatch"; exit 1; }
# Only after verification, extract and install within the approved destination.
```

Alternatively, if an already-approved mise scope exists, pin `github:akitaonrails/ai-memory@<reviewed-version>` and confirm its checksum verification and resolved artifact before use; do not copy upstream's unpinned `mise use -g` example. Never use `releases/latest`, a curl-to-shell pipeline, `cargo install ai-memory` (unrelated crate), or silent global/user-home writes. Binary absence alone never blocks unrelated Chaldea work.

When the binary exists but status cannot reach the configured endpoint, inspect URL, auth and approved service ownership first. `ai-memory init` does not start a server. Starting `ai-memory serve --transport http --bind 127.0.0.1:49374`, setting up a persistent service, creating a data directory, adding a remote endpoint or credentials are separate approved changes, **not** automatic repairs. Prefer an existing healthy server. No LLM provider, embeddings, bootstrap or historical backfill is needed for provider-free scoped recall and lifecycle capture.

### Selected harness registration and routing

Inspect actual `ai-memory install-mcp --help`, `install-hooks --help` and the harness's own config/schema first. For a selected harness, the following forms **preview without changing target configuration or installing skills**; keep endpoint and auth out of shared output. The CLI may still create runtime logs under its data directory, even in print mode. Where filesystem writes are prohibited, use an approved isolated data/config directory or do not execute the CLI; preview is not a zero-write guarantee.

```bash
ai-memory install-mcp --client <supported-client> [--config-file <approved-mcp-config>]
ai-memory install-hooks --agent <supported-agent> [--config-file <approved-hook-config>]
ai-memory install-instructions --target <approved-AGENTS-or-CLAUDE-file> --no-skills --print
```

Inspect each destination and the existing Orca/third-party handlers before any change. **Only with separate authorization** for the exact selected harness, destinations, server/auth and capture policy, add `--apply` to its `install-mcp` and/or `install-hooks` preview; these are independent operations. OMP generated hooks may target a profile (`--profile <actual-profile>`), not necessarily the default home; `--config-file` overrides the target. For Claude Code only, `install-mcp --session-aware` may forward lifecycle IDs when configured with server per-session routing; static clients still require explicit scope. Reload that harness and verify MCP and hook capability separately. Installing Chaldea never authorizes either registration, a service, global config or provider transmission.

`install-instructions` is **different**: without `--print` it mutates the target **and installs managed Agent Skills by default**. If the routing snippet is authorized, apply it with `--target <approved-file> --no-skills` to preserve existing skill roots and Chaldea/project blocks. Installing ai-memory's project skills is an additional decision: set `--skills-scope project --skills-agent <selected-agent> --skills-target-dir <approved-root>` for an explicitly approved skill root; preview payloads and destination with `ai-memory install-skills --target-dir <approved-root> --print` first. Only then allow `install-instructions` to install those skills without `--no-skills`; inspect conflicts and never `--skills-force` over unmanaged skills. Scope the target explicitly rather than relying on auto-detection that can write both AGENTS.md and CLAUDE.md. Capture exclusions use the actual marker's `[capture] ignore_paths = [...]` syntax; they match recognized file-tool paths, **not** shell/free-form patches, prompts, assistant text or all secrets. Current native hooks/generated extensions and legacy scripts can differ; check policy capability and effective exclusions before capture, not just file presence.

Bootstrap ingests project sources and requires provider/data approval; `ai-memory bootstrap --dry-run` only previews a separately chosen adoption. Backfill historical sessions only with explicit authorization for that history and destination. Provider/embedding setup, service persistence and changes to server-side data are separate choices, not readiness prerequisites.

### Exact-session closure for approved Codex/agy integration

At actual session end only, resolve the exact native session ID and canonical scope; inspect whether native SessionEnd has already created its summary/handoff. If already closed, record that evidence instead of finalizing twice. When manual closure is required and approved, use only the applicable command from the target project:

```bash
ai-memory finalize-session --agent codex --workspace <exact-workspace> --project <exact-project> --session-id <exact-id> --json
ai-memory finalize-session --agent antigravity-cli --workspace <exact-workspace> --project <exact-project> --session-id <exact-id> --json
```

Never use `--all` or `--all-owners`, guess a session ID, or treat a turn-level Stop/task-end as session termination. Verify that exact session's closure, summary, and handoff separately; a command exit is not proof of all three or of next-session receipt. Lifecycle-only sessions can lack summary/handoff, so a permitted verification session must contain real nonsecret work. Use [context's schedule](../skills/context/SKILL.md#recall-and-storage-points) for manual handoff only when needed/permitted or explicitly requested, without duplicating the automatic one.

### Historical field evidence — degaza-v2, 2026-09-26 (not installation instructions)

That execution observed ai-memory 2.4.0 via a Homebrew tap, a macOS LaunchAgent, and status/log evidence for its approved persistent server; it also recorded 22 sessions/5,782 events after backfill, with codex 16/16 and omp 6/6 captured. Those measurements do not establish current release availability, speed, connection or capture here. The run found a missing `.ai-memory.toml` prevented its configured capture, and a Codex hook trust prompt needed user review. Current default denylist and optional allowlist behavior differ: inspect this install's effective policy and doctor output, do not generalize that absence always drops capture. Preserve the original evidence in the [research inventory](00-research.md), not as a reusable install command.

## 3. Mnemosyne — optional installation, ingestion, hooks, MCP and skills

Historical source instructions for this optional external tool required a Python 3.11+ virtual environment. For reproducible operations, pin a reviewed external release/commit; the original unpinned example is not a production pin:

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

## 4. Orca registration and managed runs — historical 1.4.212 examples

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

## 5. Post-installation acceptance

Apply only the selected integration's checks; optional tools are not universal package requirements:

- **Portable:** repeat the same managed selection or direct installer command with `--check` instead of applying changes. Confirm every selected skill file (23 for verified stable `v0.41.0`, 26 for this tree), both license notices, the AGENTS block and managed legacy migration. Separately confirm actual discovered paths/versions after reload. **Native-only:** pinned plugin identity, registration/invocation, native routing and bundled license; no portable install/check requirement.
- **Default ai-memory readiness:** record binary/version, existing server or disconnection, exact canonical scope, selected harness MCP listing and actual permitted coordinator recall or a separately approved scoped probe (otherwise record not run). When capture is separately approved, inspect hook support/policy, `ai-memory doctor --workspace <exact-workspace> --project <exact-project> --json` coverage and nonsecret exact-session observation evidence. At actual session end only, inspect finalization/summary/handoff and next-harness receipt where applicable. Static MCP calls specify both workspace and project. Missing binary is not a blocker to unrelated work; no bootstrap/backfill/provider is implied.
- **Approved Mnemosyne:** selected hook status, a permitted test-source edit followed by CLI/MCP entity/source queries and recorded wiki-doctor warnings.
- **Approved Orca:** actual cwd, harness and input-readiness evidence, then the [operating manual](workflow.md)'s dispatch receipt/completion contract using current version-matched syntax.

Report configuration presence, MCP listing, capture, recall, closure and live provider success separately. Do not group failed/unrun items under “installation complete.” Restore only affected changes from timestamped/original-state backups; never erase ai-memory DB/wiki or Mnemosyne originals/graph as installation recovery. Record Testing, Risk, How to revert and remaining evidence limits.

## 6. Lean toolchain

Lean 4 is Chaldea's default formal-methods tool ([D022](DECISIONS.md#d022--lean-as-the-default-formal-methods-tool)). The owner's standing approval lets an agent install and upgrade it to the latest release without asking per task, within this scope only: [elan](https://github.com/leanprover/elan) in the user's home (`~/.elan`, `%USERPROFILE%\.elan` on Windows), the user `PATH` entry elan's installer adds for `~/.elan/bin`, and Lean toolchains that elan downloads. No administrator rights, system package manager, shell profile beyond that `PATH` entry, or other global setting. A read-only request (a version check, a reviewer) still changes nothing. `install.sh` never installs Lean; it prints a `NOTICE` when `elan` is not on `PATH`.

**Detect.** `elan --version`, `elan show`, `lean --version`, `lake --version`. Compare with the latest elan release tag and the version `stable` resolves to; record paths and versions in `context_end`.

**Install the latest elan.** Do not pipe a download into a shell.
1. Read `https://api.github.com/repos/leanprover/elan/releases/latest`; take `tag_name` and the asset for the platform: `elan-x86_64-pc-windows-msvc.zip`, `elan-x86_64-unknown-linux-gnu.tar.gz`, `elan-aarch64-unknown-linux-gnu.tar.gz`, `elan-x86_64-apple-darwin.tar.gz` or `elan-aarch64-apple-darwin.tar.gz`.
2. Download that asset and compare its SHA-256 with the asset's `digest` (`sha256:<hex>`). A missing digest or a mismatch stops the install; record it as a blocker.
3. Extract it to a new temporary directory and run `elan-init -y --default-toolchain stable` (`elan-init.exe` on Windows). Open a new shell or prepend `~/.elan/bin` to `PATH` for the current one, then run the detect commands.

**Upgrade.** `elan self update`, then `elan toolchain install stable`, then the detect commands. Remove an old toolchain only when no project's `lean-toolchain` names it.

**Project pins.** A project's `lean-toolchain` file pins its Lean version, and elan downloads that version on first `lake build`. Moving a pin to the newest stable release is an ordinary change: edit `lean-toolchain`, run `lake update` when the project has dependencies, then `lake build` with no `sorry` warning, and send it through the normal verification and review. Upgrading elan never changes a pin.
