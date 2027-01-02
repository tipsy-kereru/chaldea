# CHALDEA

**Continuous Hands-off Agentic Loop for Development, Evaluation & Assurance**

Chaldea is a workflow skill package for coding agents. It connects an approved goal to implementation, executable verification, independent review, improvements, and the next approved task—inside the agent harness you already use.

The goal is fewer repeated instructions such as “continue,” not fewer quality checks. **Hands-off means working autonomously within an agreed scope:** the agent proceeds through ready work, while new permissions, unresolved risks, and decisions outside that scope remain explicit gates.

**Source package: 0.48.0.** [VERSION](VERSION) is authoritative. Confirm the remote tag before installing and the loaded version after restarting your harness. See the [changelog](CHANGELOG.md) and [installation guide](docs/install.md#0-version-pinned-installation-and-upgrades).

**Upgrading from Python?** The installer, package verifier and optional unattended runner now use Rust. The portable skills keep their names. Use `bash install.sh` from the new package; for unattended runs, [stop the old supervisor and back up its SQLite database](docs/unattended.md#cli-quick-reference) before switching to `chaldea-runtime`.

## Index for agents

| If you need | Read |
|---|---|
| Rules for working on this repository, or to install or upgrade Chaldea | [AGENTS.md](AGENTS.md) |
| A one-page orientation for an agent or bot using Chaldea | [agent guide](docs/agent-guide.md) |
| The skill inventory | [catalog](skills/catalog.json) |
| The whole approved loop, or one skill chosen for a request | [run](skills/run/SKILL.md), [route](skills/route/SKILL.md) |
| Roles, states, review rounds and report fields | [workflow](docs/workflow.md) |
| Installation, version checks and upgrades | [installation guide](docs/install.md) |
| Why a rule exists, and what was not adopted | [decisions](docs/DECISIONS.md) |
| The order in which automation is trusted | [roadmap](docs/ROADMAP.md) |
| What changed in each version | [changelog](CHANGELOG.md) |
| Project AGENTS.md, PR and review templates | [templates](templates/AGENTS.md) |

## Why Chaldea

Coding agents can implement a change yet leave the surrounding work unfinished: verification may cover the wrong revision, a review may lack independent evidence, or the next task may lose the context and authority of the previous one. Chaldea makes that workflow explicit rather than treating an agent's final message as proof of completion.

- **One workflow owner.** `chal:run` owns the approved task queue, dependencies, review rounds, and completion transitions. Workers and reviewers do not create competing loops.
- **Automatic execution handoff.** For approved implementation work, `chal:run` generates the task plan and [starts or rejoins the Rust supervisor](docs/unattended.md#automatic-workflow-handoff). A trusted matching binary, policy and authorized budget are prerequisites. Questions and standalone reviews do not launch it.
- **Evidence before completion.** Real behavior, required checks, saved files, and the reviewed revision must agree. A passing test command alone does not prove the requested behavior works.
- **Independent quality checks.** Read-only review, conditional security review, stable finding triage, and a maximum of three review rounds keep correction bounded and accountable.
- **Context that carries forward.** When long work risks being lost, [handoff notes](docs/workflow.md#knowledge-continuity) preserve findings, failed approaches and evidence references for the next worker. Independent reviewers get objective evidence instead.
- **Incremental loading.** `chal:route` selects and executes the relevant skill; a focused investigation does not need the entire development workflow.

Chaldea is **not an always-on daemon, a replacement agent harness, or an automatic-merge service**. Its skills guide the agent; actual process lifetime, event delivery, permissions, and command discovery remain properties of the selected harness. It does not guarantee automatic recovery from every session interruption. Hooks, external memory services, browsers, and messaging integrations are not installed merely to enable the workflow.

## Start with a task

Use English or Korean. Documentation is written in English; agents should answer in the user's language unless the user specifies another language or format.

```text
/chal:init Check this project's installed version and perform the necessary setup or upgrade. Preserve existing project rules and the actual skill root.
/chal:init Compare versions only. Do not install, upgrade, or modify files.
/chal:discover Interview me about a team-invite feature before we plan anything.
/chal:discover Grill me on this migration plan.
/chal:discover Reframe this idea: users edit offline and reconcile changes when they reconnect.
/chal:run Implement the approved login-fix milestone, verify the behavior, and complete independent review.
/chal:route Investigate duplicate payment attempts without modifying files.
/chal:review Review the current changes against project requirements and execution evidence.
```

Korean requests use the same scope and permission rules:

```text
/chal:init 이 프로젝트의 버전을 비교하고 필요한 초기화·갱신을 진행해. 기존 규칙과 스킬 경로는 유지해.
/chal:discover 만들기 전에 이 아이디어를 인터뷰 방식으로 같이 정리해 줘.
/chal:discover 내 계획 파고들어 봐.
/chal:route 오프라인에서 편집하고 재접속하면 변경 사항을 합치는 기능을 전문 용어로 재정의해 줘.
/chal:route 작업자가 중단돼도 다른 작업자가 이어서 처리하고 결제는 두 번 되지 않도록 계획만 세워 줘.
/chal:run 승인된 마일스톤을 구현·검증·독립 리뷰까지 진행해.
/chal:route 이 오류의 원인만 조사해. 파일은 수정하지 마.
```

### Invocation depends on the harness

| Environment | Discovery and invocation |
|---|---|
| Claude Code plugin | Plugin name `chal` and skill `run` provide `/chal:run`; the remaining skills use `/chal:<name>`. Verify actual registration and invocation in the selected installation. |
| Cursor plugin | `.cursor-plugin/plugin.json` exposes the same `skills/` sources. Verify the installed Cursor version's supported discovery and command surface. |
| OMP, Codex, and other Agent Skills harnesses | Portable installs expose `chal-run`, `chal-route`, and the other `chal-<name>` skills. Managed project routing maps logical `chal:<name>` requests to those files; this does not universally register colon-style slash commands. |

Choose plugin or portable installation for a given harness, not both. Reading a source file is not proof that a native command was discovered. See [invocation and plugin loading](docs/install.md#invocation-and-plugin-loading).

## The workflow

One `chal:run` owns the queue, authority, and review rounds. Establish task context once and reuse it until relevant inputs change.

```mermaid
flowchart TD
    Goal["Approved goal, scope and DoD"] --> Run["chal:run selects a ready task and establishes context"]
    Run --> Work["Execute the selected skill"]
    Work --> Verify{"Required verification passes?"}
    Work -->|"Missing authority or blocked"| Stop["Stop and report the blocker"]
    Verify -->|"Fixable failure"| Work
    Verify -->|"Same failure three times in a row, or blocked"| Stop
    Verify -->|"Yes"| Delivery["Commit / PR only when in scope"]
    Delivery --> Review{"Independent review"}
    Review -->|"Changes requested, rounds 1-2"| Work
    Review -->|"No final PASS at round 3"| Stop
    Review -->|"PASS"| Gates{"Same-revision evidence and required gates satisfied?"}
    Gates -->|"No"| Stop
    Gates -->|"Yes"| Next{"More approved work?"}
    Next -->|"Yes"| Run
    Next -->|"No"| Done["Record context_end and report completion"]
```

`chal:route` is a focused entry point. It executes the selected skill rather than only recommending one. An investigation remains read-only; a review remains read-only; an existing run retains its task, dispatch, round, revision, authority, and Definition of Done (DoD).

A local-only task can finish without creating a commit or PR when the project permits that scope. If the DoD requires a PR, CI result, human approval, or delivery receipt, the agent must obtain the actual evidence or report the affected work as blocked. A low-risk assessment or AI PASS does not create merge permission.

### Twenty-four skills

| Skill | Responsibility |
|---|---|
| [`chal:run`](skills/run/SKILL.md) | Own the approved milestone queue and development–verification–review loop. |
| [`chal:persistent`](skills/persistent/SKILL.md) | Request supervised execution or recovery through the same coordinator, without an interactive fallback. |
| [`chal:route`](skills/route/SKILL.md) | Classify a request and execute the appropriate skill. |
| [`chal:init`](skills/init/SKILL.md) | Compare versions, prepare the project, and perform necessary scoped upgrades. |
| [`chal:context`](skills/context/SKILL.md) | Establish and reconcile task context against current source and reports. |
| [`chal:discover`](skills/discover/SKILL.md) | Reframe an idea in expert terms, interview one question at a time or stress-test a plan in rounds. A rewrite alone is not an approved brief. |
| [`chal:harness`](skills/harness/SKILL.md) | Discover installed harnesses, real logins, remaining usage and Artificial Analysis model rankings, show the recorded policy read-only, or recommend and with confirmation save coordinator, worker-tier, reviewer, usage-limit fallback and approval rows. |
| [`chal:optimize`](skills/optimize/SKILL.md) | Improve one approved metric over a bounded series of measured attempts; uses paper-moon when it is installed and existing authority covers its branch and commits, otherwise a small built-in loop. |
| [`chal:plan`](skills/plan/SKILL.md) | Define scope, dependencies, ownership, and executable completion criteria. |
| [`chal:investigate`](skills/investigate/SKILL.md) | Investigate structure, causes, and prior decisions without modifying files. |
| [`chal:implement`](skills/implement/SKILL.md) | Implement approved behavior and migrate affected callers. |
| [`chal:debug`](skills/debug/SKILL.md) | Reproduce, identify the cause, fix, and exercise the same path again. |
| [`chal:refactor`](skills/refactor/SKILL.md) | Improve structure while preserving observable behavior. |
| [`chal:verify`](skills/verify/SKILL.md) | Exercise real behavior, non-interruptive UI checks, and required checks against an identified revision. |
| [`chal:ratchet`](skills/ratchet/SKILL.md) | Build verification-first pre-review dossiers (read-only) and, with write approval, promote recurring review defects into executable constraints with defect fixtures. |
| [`chal:ruminate`](skills/ruminate/SKILL.md) | Find repeated corrections, failures and successful strategies across independent project tasks. Read-only. |
| [`chal:meditate`](skills/meditate/SKILL.md) | Reconcile conflicting lessons and propose improvements with controls and approval requirements. Read-only. |
| [`chal:review`](skills/review/SKILL.md) | Perform independent, read-only review against project defect criteria. |
| [`chal:security-review`](skills/security-review/SKILL.md) | Review changes to trust boundaries, installation, permissions, and CI. |
| [`chal:review-triage`](skills/review-triage/SKILL.md) | Record the evidence-based disposition of each finding. |
| [`chal:ci-gate`](skills/ci-gate/SKILL.md) | Check required CI results, missing checks, and stale revisions. |
| [`chal:risk`](skills/risk/SKILL.md) | Determine content-based risk and required human approvals. |
| [`chal:recovery`](skills/recovery/SKILL.md) | Define and verify observation, interruption, recovery conditions, and user-confirmed cleanup of stale sessions/processes from prior runs. |
| [`chal:review-eval`](skills/review-eval/SKILL.md) | Evaluate reviews, [compare instructions](docs/workflow.md#instruction-ablation) or [score resume quality and cost](docs/workflow.md#resume-benchmark) on approved cases. |
| [`chal:respond`](skills/respond/SKILL.md) | Produce clear, actionable responses in the user's chosen language and format. |
| [`chal:update`](skills/update/SKILL.md) | Inspect versions read-only or perform an explicitly authorized pinned upgrade. |

## Installation

**Install once, choose per project.** From a [verified platform archive](docs/install.md#private-global-installation-and-project-selection), preview `bash install.sh install --global --check` (add `--home ABS` for a custom root). Approve the package and its per-user location with `--yes` instead of `--check`, then repeat the check. The verified installer can now find that root for `doctor` and `init` without `--home`. No project, PATH entry or running service changes. No Rust or Python needed with a prebuilt package.

Use the private `bin/chaldea` (`.exe` on Windows) to run `chaldea doctor --project PATH` and preview `chaldea init --project PATH --check`. Prefer a verified global version for a new project only if the harness can select it. Keep existing local installations local unless you choose otherwise. [First use and older projects](docs/install.md#private-global-installation-and-project-selection) covers selection, version pins and independent updates. Native plugins stay separate.

**Direct portable install.** For an existing `--skills-dir` or a skills-only installation, keep the original project and root. Use Bash 3.2+ and the matching installer. For a published release, verify the stable tag and read that checkout's instructions first. This example uses approved local source:

```bash
# Source checkout only, before using the read-only installer:
cargo build --release --locked -p chaldea-install
bash install.sh --version
bash install.sh --project /absolute/project --target agents --skills-dir /absolute/approved/skills --check
bash install.sh --project /absolute/project --target agents --skills-dir /absolute/approved/skills
bash install.sh --project /absolute/project --target agents --skills-dir /absolute/approved/skills --check
```

For this direct installer, `--skills-dir` overrides `~/.agents/skills/` or, with `--target claude`, `~/.claude/skills/`. These shared directories are not versioned global packages. Installation manages the twenty-six `chal-<name>/SKILL.md` files, `chal-run/LICENSE` (Chaldea), `chal-respond/LICENSE` (upstream MIT), and the project's managed routing block. It preserves other rules and does not configure MCP, hooks, global plugins, branch protection or automatic merging.

To install or upgrade the Rust engine in the same transaction, use the verified platform package and add `--runtime-dir /absolute/trusted/bin` to both checks and the install. See [runtime installation](docs/install.md#installing-the-runtime-with-portable-skills). This never starts the manager.

For automatic handoff in **ordinary OMP** as well as standalone sessions, [register a private workflow host](docs/install.md#registering-a-workflow-host) with `--workflow-host /absolute/trusted/host`. On an authorized implementation request, `chal:run` checks the registration, prepares the approved plan and starts or reattaches to the Rust manager. No wrapper, startup hook or second dispatcher is required.

`--check` is read-only: **0** means a match, **1** means missing content or migration/drift, and **2** means invalid input or an unsafe conflict. Reinstalling an identical package preserves bytes and modification times. Actual harness discovery, loaded version, and supported command invocation must be checked separately.

`chal:init` offers [pstack](docs/install.md#pstack-companion-check) separately and remembers a decline. With a full install, route and run leaves can [look up a helper](skills/route/SKILL.md#optional-pstack-helper-lookup) for one step. Without it, all twenty-six Chaldea skills work unchanged. Likewise, `chal:plan` can search the optional [Deft MCP](docs/install.md#deft-mcp-companion) skill directory when you ask for external skill research; init only mentions how to set it up.

### Memory setup and lifecycle

**ai-memory is the default memory integration; Mnemosyne is optional.** `chal:init` checks ai-memory installation/version, server, canonical project scope, selected harness MCP recall, and capture readiness separately. Follow the [readiness and installation procedure](docs/install.md#2-ai-memory-readiness-and-installation) for missing wiring. This preference grants no automatic service/MCP/hook/provider installation, and missing memory does not block unrelated coding; use repository reports/source unless the project's DoD requires the integration.

With [trusted settings controls](docs/workflow.md#memory-and-the-next-task), preview `chal:settings project memory_sources both` to combine ai-memory history with a maintained Mnemosyne graph, or `chal:settings global recall focused` to read only for relevant history, evidence, repair or retry. Confirm changes in the host, not through prompt text. Each project choice overrides its global default. `memory_sources` accepts `ai-memory`, `mnemosyne`, `both` or `off`; `off` skips automatic reads including handoffs. Explicit requests remain subject to policy.

By default (`recall auto`), the trusted coordinator queries each selected and authorized source once at task start. It checks results against current source and records IDs and limitations. Workers reuse vetted evidence; reviewers get no memory. The runtime does not query memory providers. [Context's recall/storage schedule](skills/context/SKILL.md#recall-and-storage-points) separates these reads from task reports, capture, durable writes and session handoffs. A setting is neither permission nor proof of recall.

## Version-aware project upgrades

The v0.12.0 installer did not put Python scripts in the portable skill root. A normal upgrade leaves the old source directory alone. To retire a **separate, stopped v0.12.0 package**, follow the [cleanup procedure](docs/install.md#retiring-a-python-package-during-a-portable-upgrade). Add `--legacy-python-root /absolute/retired-chaldea` to both checks and the install command. Review `LEGACY_MANAGED` paths before applying: the installer backs up and removes only matching scripts, including the old launcher. Modified scripts block the upgrade.

`chal:init` compares the selected source VERSION with both the managed project declaration and actual installed metadata. Successful setup records one line:

```text
Chaldea version: 0.48.0
```

| Existing declaration | Init behavior |
|---|---|
| Missing | Treat as unversioned legacy; inspect actual installation before choosing necessary setup or upgrade. |
| Lower than the selected version | Respect pins and skips. Preview an upgrade in the same approved project, harness and mode. A global update alone never changes project selections. |
| Equal | Check consistency; avoid unnecessary writes and repair only applicable drift. |
| Higher | Do not automatically downgrade the declaration or newer installed metadata. |

Comparison-only requests never normalize markers or migrate files. Source development does not authorize updating a home installation or another project.

For an existing project, init recognizes managed package identifiers and preserves backups while moving to the current namespace. Project-root `.caldea` or `.calidea` state—whether a regular file or a directory—can be migrated to `.chaldea`, with the original retained as `.caldea-backup` or `.calidea-backup`; occupied backup names receive a numeric suffix instead of being overwritten. Opaque state contents remain unchanged. Managed routing references are regenerated, not arbitrary user source or configuration text.

Preflight refuses occupied destinations, ambiguous legacy roots, unsafe paths, or conflicting ownership before installation writes. State moves and rollback must not replace a destination that appears later; unsupported atomic no-replace operations fail closed, with backups retained for recovery. Existing backup trees and unrelated project data are not migration candidates. See the [complete upgrade contract](docs/install.md#0-version-pinned-installation-and-upgrades).

Native-plugin-only setup can use `bash install.sh --project <approved-project> --project-state-only` from the selected source for that bounded state migration, with read-only `--check` before and after. This helper does not install portable skills or change AGENTS; native plugin metadata checks and native routing updates remain separate requirements.

## Documentation and verification

The optional `chaldea-settings` Rust library resolves preferences without a running supervisor, hooks or network access. It is a source dependency for host integrations, not an installer action. A project can tighten a limit, but cannot grant permissions or enable an adapter. See [settings ownership](docs/DECISIONS.md#d034--scoped-preferences-without-execution-authority).

[Settings controls](docs/workflow.md#settings-controls) expose `chal:settings`, `chal:mode` and `chal:status` to trusted Rust hosts. They are logical operations, not new portable skills or automatically installed slash commands.

[Session checkpoints](docs/workflow.md#interactive-session-checkpoints) keep overrides branch-local across resume and compaction. Restoration never starts work. Host integration and delivery still require separate verification.

[Compare Claude Code, Codex and OMP](docs/workflow.md#using-one-project-across-harnesses) before sharing a project. The guide covers session isolation, conflicting saves, upgrades and recovery without deleting settings.

[OMP and Pi](docs/workflow.md#standalone-omp-and-pi) can load an optional, explicitly trusted extension for branch-local `/chal-mode`, `/chal-settings` and `/chal-status`. It is not a dispatch adapter. Persistent edits are previews only.

[Claude Code](docs/workflow.md#standalone-claude-code), [Codex](docs/workflow.md#standalone-codex) and [Antigravity CLI](docs/workflow.md#standalone-antigravity-cli) can receive change-only guidance through explicitly trusted command hooks. They never act on submitted text as a settings command or start a workflow.

[Managed turns](docs/unattended.md#managed-turns) use the runtime's own assignment. Opt into project and personal preferences at `start` with `--settings-global` and `--settings-host`. Changing mode never changes a live role, starts another run or removes review.

For [host resource limits](docs/unattended.md#host-resource-limits), point participating supervisors at the same private, writable host directory. They share worker, reviewer and heavy-job reservations and check available memory before execution.

- [Installation and upgrades](docs/install.md): pinned releases, project migration, native/portable discovery, and optional integrations.
- [Workflow manual](docs/workflow.md): roles, transitions, evidence, reviews, and recovery.
- [Local UI verification](docs/ui-verification.md): non-interruptive Flashwright/cua-driver verification, continuous focus checks, local VLM rubric receipts, and the two-window synthetic pilot.
- [Project template](templates/AGENTS.md), [review criteria](templates/REVIEW.md), and [PR evidence template](templates/PULL_REQUEST.md).
- [Decisions](docs/DECISIONS.md) and [verification records](docs/VERIFICATION.md): recorded authority, actual outcomes, and unverified boundaries.
- [Roadmap](docs/ROADMAP.md) and [research notes](docs/00-research.md): trust progression and source provenance.
- [Formal model](formal/README.md) (D022): Lean, Chaldea's default formal-methods tool, proves part of the `chal:run` safety invariants and drives a trace checker; the CI job `formal` builds it; not part of the installed package. [Lean toolchain](docs/install.md#6-lean-toolchain) covers agent install and upgrade.
- [Workflow runtime](docs/unattended.md) (D032, D035): single-host Rust/SQLite run manager with Lean-modeled fencing and outbox invariants, harness permission checks, consolidated decisions and read-only Orca observation. Platform archives include the binary. The skill installer never starts it.

```bash
bash -n install.sh
cargo run --locked -p chaldea-verify
cargo test --workspace --locked
```

To replay supervisor traces and build a platform archive:

```bash
(cd formal && lake build)
cargo run --locked -p chaldea-runtime --bin chaldea-experiments -- --mode subprocess-cli --stability-seconds 0.05
cargo build --release --workspace --locked
bash scripts/package.sh
```

Package verification checks skill inventory, metadata, links, manifests, Bash syntax, whitespace, and seeded-source SHA-256 values. Installation checks exercise isolated upgrades, backups, idempotence, read-only behavior, rollback, and conflicts. These results do not establish native invocation, remote merge enforcement, external-service success, or uninterrupted autonomous operation.

Authored documentation is English, with English and Korean usage supported by the same skills. The four checksum-protected source references retain their original bytes and languages for provenance. Historical command transcripts remain historical evidence, not instructions for the current namespace.

## License

Original Chaldea work is licensed under the [MIT License](LICENSE).

Third-party material, including the source references and the response skill's [upstream MIT notice](skills/respond/LICENSE), retains its own terms.
