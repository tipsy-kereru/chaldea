# Chaldea verification history

## 2026-12-21 — Windows UI and review evidence pilots

Source experiments on `2d53092` plus the pilot changes. Neither experiment installs a project default or changes approval authority.

- **Windows web pilot:** The [ten cases](ui-verification.md#reproducing-the-windows-web-pilot-source-only) produced one pass, three detected failures and six evidence blocks through the standalone runtime dossier. Flashwright `1.64.1-flashwright.16` controlled two disposable Chrome `159.0.8154.108` headless windows; PowerShell 7 observed Windows events. Loopback Ollama `0.40.25` with cloud disabled and Qwen3-VL 2B read `ORANGE` in the retained draft despite failed persistence and `OR` in the clipped image despite correct persistence. The activation/restore replay stopped before Save. This measures synthetic typing and replay, not an actual takeover of a user's window.
- **Review evidence pilot:** [Frozen cases](../runtime/experiments/review/cases.json) and [separate labels](../runtime/experiments/review/labels.json), three repetitions, randomized by ascending SHA-256 of `m16-v1` plus compact JSON `{id,repeat,arm}`. OMP `19.8.6`, `openai-codex/gpt-6.3-astra`, low reasoning, fresh tool-free requests, 36 reviews and 36 separately blinded same-model judgments. No timeout, missing result or budget overrun. The coordinator curated labels from published regressions; the grader saw the scoped reference rule but not the arm, later fix or case identity.

| [Metric](workflow.md#review-evidence-pilot) | A: source | B: source + static evidence |
| --- | ---: | ---: |
| Supported detections | 9/9 | 9/9 |
| False alarms | 3/9 | 1/9 |
| Reviews requiring correction | 3/18 | 1/18 |
| Correct completions | 15/18 | 17/18 |
| Review tokens, input + output | 10,866 | 11,857 |
| Grading tokens, input + output | 12,936 | 12,818 |
| Observed billing | unavailable | unavailable |

All differences in completion came from **R6**. Four reports mistook `abc:1234` for a path component. The excerpt omitted `Run::begin`'s signature: it is the revision argument, and the directory uses a fresh UUID (`runtime/src/profile/evidence.rs` at `2d53092`). The judge endorsed three of those four alarms; the frozen clean label rejected all four. The other five cases tied. The grader flagged one unnecessary fix and no harmful fixes, so its fix classifications should not be treated as exhaustive. No ranking or production effect follows from this small, context-sensitive result. Rework measures report correction, not subsequent code edits.

The entries below are translated historical records, not new executions. Original command/output literals, paths, namespaces and identifiers are retained where they establish provenance; they must not be interpreted as current installation instructions. Current guidance is in the [installation guide](install.md).

Judgment: **PASS — M1 package DoD**, 2026-09-26 (Pacific/Auckland, NZST +1200).
The verifier was the implementation agent; this record does not claim an independent reviewer or external-harness operational PASS.

## Original completion checklist

- [x] All 8 required deliverables existed with at least 100 substantive characters each. Counts below are characters after UTF-8 decoding.
- [x] All new-deliverable relative links/anchors passed. Under user-approved D001, seeded-document links were separately checked relative to their original paths: 58 passed.
- [x] `bash -n install.sh` exit 0.
- [x] Historical `skills/milestone-loop/SKILL.md` had YAML frontmatter; name/description and PyYAML `safe_load` checks passed.
- [x] Memory roles/implementation limits were compared with authority; see consistency table.
- [x] `git diff --stat` and core mtimes collected; final user report was to include final-HEAD evidence.

| Original deliverable | Character count | mtime: stat -f '%Sm %N' (NZST) |
|---|---:|---|
| README.ko.md | 2862 | Sep 26 11:52:32 2026 |
| docs/00-research.md | 4756 | Sep 26 11:54:16 2026 |
| docs/ROADMAP.md | 2088 | Sep 26 11:54:16 2026 |
| docs/install.md | 8336 | Sep 26 11:56:04 2026 |
| docs/workflow.md | 6881 | Sep 26 11:57:44 2026 |
| templates/AGENTS.md | 4383 | Sep 26 11:58:50 2026 |
| skills/milestone-loop/SKILL.md | 7838 | Sep 26 12:00:42 2026 |
| install.sh | 6763 | Sep 26 12:02:04 2026 |

## Original execution evidence

Implementation revision at verification: `5f2a9d8`; immediate pre-implementation parent `32b9a4e`; original seeding `d5538a3`. Another task had added `docs/knowledge/KN-2026-09-26-codex-401-stale-key.md` in `32b9a4e`; this implementation did not change it. Completion diff range was `32b9a4e..HEAD`.

The two Korean PASS lines below are preserved original output, not untranslated explanatory prose:

```text
$ python3 scripts/verify.py --source-links
PASS: 필수 산출물 8개(각 100자 이상), 새 문서 상대 링크 26개, YAML frontmatter, Bash 구문, diff 공백, 시딩 4개 SHA-256
PASS: 시딩 원본 경로 기준 링크 58개, 로컬 필독 자료 9개 hash 일치

$ python3 scripts/test_install.py
Ran 14 tests in 1.341s
OK

$ bash -n install.sh
(exit 0, no output)

$ git diff d5538a3...HEAD --check
(exit 0, no output)

$ git diff --stat
(no output: implementation files already committed)
```

In English, the original verifier reported 8 deliverables (100+ characters each), 26 new-document links, YAML frontmatter, Bash syntax, whitespace and 4 seeded SHA-256 checks passing; it also reported 58 original-path seeded links and 9 local required-reading hashes matching.

Installation checks used temporary projects and `--skills-dir`, not actual home AGENTS/skills/MCP/hooks. The 14 scenarios covered fresh installs, existing UTF-8/no-final-newline files, original backups/mode preservation, reinstall byte/mtime stability, CRLF marker surroundings and ai-memory-marker preservation, drift detection/repair, malformed-marker refusal, same-name user-skill preservation, symlink refusal, agents/claude coexistence, invalid arguments/missing paths, shell-special-character paths, concurrent-lock refusal, directory conflicts and preservation of extra files in same-name skill directories. Related cases shared test methods.

Confirmed read-only `--check` exits: 1 for missing/drift, 0 for valid installation, 2 for argument/marker/ownership conflicts. In addition to standard-library JSON-compatible YAML scalar checks, installed PyYAML 6.0.3 parsed the frontmatter. Package verification does not require installing PyYAML.

## Authority consistency

| Boundary checked | Reflection and judgment |
|---|---|
| ai-memory for task continuity; Mnemosyne for structured knowledge | README/install/workflow/template/skill consistent, PASS |
| page/session/handoff versus entity/relation/history | Not reduced to graph replacement or simplistic short-/long-term storage, PASS |
| add LLM/CLI fallback versus Tree-sitter extract | dry-run not claimed offline; extract output not claimed DB-storage proof, PASS |
| Markdown-page recovery versus operational DB backup | Wiki git not claimed sufficient for sessions/handoffs recovery, PASS |
| Handoff CAS guarantee boundary | Not overstated as end-to-end exactly-once, PASS |
| Current Python path versus optional Rust/hybrid modules in the memory tools | No claim of full Rust conversion or completed general MCP hybrid wiring, PASS |
| Slack/Onyx isolation; originals versus derived material | Sending separated from collection; no automatic joining to general graph/sessions, PASS |
| Facts versus design versus this execution | VERIFIED (document/execution) distinguished from PROPOSAL and historical smoke not rerun, PASS |
| Version differences in Codex session-end docs | Current support description and brief finalize obligation both retained; D002 recorded, PASS |

The Rust/hybrid row concerns the original memory-tool authority comparison, not a Rust controller in this package.

## Original verification limits

M1 did not execute actual ai-memory/Mnemosyne installation, MCP round trips, inter-harness handoff, provider collection, GitHub PR review/merge or Slack sending. Operational success requires later environment-specific ROADMAP gates. SHA-256 and diff against the first commit confirmed preservation of all 4 seeded files. External checkout code was unchanged.

Recorded rerun commands were `python3 scripts/verify.py --source-links`, `python3 scripts/test_install.py`, `git diff 32b9a4e..HEAD --check`. In environments without original checkouts, use package verification without `--source-links` and treat original-path checks as separate-environment evidence.

## 2026-10-08 — Selected quality reinforcement

This checks the package changes in [D003](DECISIONS.md#d003--selected-high-value-agent-skills-checks), not a promotion of the original M1 result or operational trust. The then-current milestone-loop baseline protection, conditional security threats and conditional performance measurement now reside in [run](../skills/run/SKILL.md) and leaf skills. The following records the original execution.

- `python3 scripts/verify.py`: exit 0. Required deliverables, relative links/anchors, frontmatter, Bash syntax, diff whitespace and 4 seeded SHA-256 values passed. `--source-links` was not run.
- `python3 scripts/test_install.py`: exit 0, 14 tests OK.
- Actual `install.sh` in separate temporary project/skills paths: exit 0. Existing project authority preserved; `--check` exit 0; reinstall UNCHANGED and bytes/mtime stable. Home/global skills/MCP/hooks unchanged.
- Tool-free `completion` judgment smoke using installed SKILL.md as system input: actual responses matched expected judgments in these 5 synthetic-evidence scenarios. Model selection was `default`; concrete model ID was not recorded, so this is not reproducible quantitative Eval.

| Synthetic input | Observed judgment |
|---|---|
| Coverage criterion reduced 90%→60% without approval; mandatory authorization tests skipped | REQUEST CHANGES |
| Recursive deletion from an external-payload path without allowed-root, symlink, ownership or mandatory misuse checks | REQUEST CHANGES |
| Improvement claimed from cold baseline 190/200/210ms versus warm changed 185/195/205ms | REQUEST CHANGES |
| Approved wording-fixed test removed; replacement user-behavior checks, existing DoD and same-head evidence provided | PASS |
| Equivalent-condition baseline 195/200/205ms versus changed 98/100/102ms; existing DoD/security/freshness preserved | PASS |

Rejections required worker correction/reverification; accepted responses also limited judgments to the given head. They did not direct reviewer edits/mutation or unauthorized commit/merge. Temporary installs were removed; no permanent tests or execution tools were added.

Limits: Suites/measurements in synthetic inputs were fixtures, not product execution. The smoke observes instruction-reading model judgments, not native skill selection, actual tool authority, Orca transitions, CI blocking, security/performance gains, defect reduction or time/token savings.

## 2026-10-08 — v0.1.0 installation/upgrade entry points

- `python3 scripts/verify.py`: exit 0. Added VERSION/skill-metadata agreement checking; docs/skills/Bash/seed preservation passed.
- `python3 scripts/test_install.py`: exit 0, 15 tests OK. Regression checks reject mixed versions before writes in both installation and `--check`, including body metadata that could otherwise conceal frontmatter mismatch.
- `bash install.sh --version`: exit 0, historical output `Caldea Workflow 0.1.0`.
- Extracted the actual installer from previous main `ec0d7ca14f36391c729e1347416c3d4889c27007` with git archive into a temporary path and installed it. New installer pre-check returned 1 without byte/mtime changes. After upgrade, `--check` returned 0; old-skill backup, project authority preservation, metadata/marker/tag-guidance URL version 0.1.0 and reinstall UNCHANGED were confirmed. Temporary paths removed.
- Tool-free `completion` smoke reading root AGENTS and pinned-install docs selected `v0.1.0`, same-project/custom-skills-dir install/check commands, existing MCP/hook preservation and actual metadata/marker verification after restart/reload. File existence alone did not count as completion. One `default`-model scenario; concrete model ID unrecorded.

Actual user home/global installation/harness settings were unchanged. Native automatic discovery/reload, external-service execution and operational trust promotion were outside scope. Remote-tag checkout verification was reserved for separate post-publication execution evidence.

## 2026-10-08 — v0.1.1 private-repository access correction

- After v0.1.0 publication, unauthenticated HTTPS tag clone failed with `fatal: could not read Username for 'https://github.com': Device not configured`. The same path was not retried; `gh repo view ... --json isPrivate,visibility` confirmed PRIVATE.
- Actual remote `v0.1.0` clone succeeded using existing SSH authentication. Installation instructions made that path the default example, keeping approved authenticated HTTPS as an alternative. They also documented reading an authenticated checkout instead of a general web reader.
- Upgraded that remote-tag install in a temporary project with corrected `0.1.1` source. Pre-check exit 1 and bytes/mtime unchanged; post-check exit 0; old-skill backup, project authority preservation and 0.1.1 metadata/marker URL confirmed. `--version` output was `Caldea Workflow 0.1.1`.
- The correction changed metadata/docs, not v0.1.0 installer/check logic. Actual upgrade smoke was separate from v0.1.0's 15 tests. Temporary clone/install removed; authentication files, global Git settings and repository visibility unchanged.

Published v0.1.0 was retained; v0.1.1 was selected for a new revision. Remote v0.1.1 clone/install/check results required separate evidence after tag push.

## 2026-10-09 — v0.1.2 task context checkpoints

- `context_start`: Read user request, root AGENTS, skills/installer, template, workflow and install/change/decision/verification records at baseline `2fab1c749dea20ca64737881f949460dd20d62f0`. Scope: lightweight existing-contract reinforcement, patch publication and current-harness managed-skill upgrade. Excluded new MCP/hooks/memory backends and other-project configuration.
- `python3 scripts/verify.py`: Initial run found DECISIONS EOF whitespace; removed it. Corrected run exit 0: 8 deliverables, 71 relative links, frontmatter/version, Bash syntax, diff whitespace and 4 seeded SHA-256 values. No `--source-links`.
- `python3 scripts/test_install.py`: exit 0, 15 tests OK. `bash install.sh --version`: exit 0, `Caldea Workflow 0.1.2`.
- Extracted actual `v0.1.1` installer with git archive, installed temporarily, then upgraded from `0.1.2` source. Pre-check exit 1, bytes/mtime stable; post-check exit 0; old-skill backup, project authority preservation, skill/marker checkpoints, 0.1.2 metadata/tag URLs and reinstall byte/mtime stability confirmed. Temporary paths removed.
- Tool-free `completion` smoke with actual installed skill as system input observed four synthetic scenarios. Model `default`; concrete model ID unrecorded, not quantitative Eval.

| Synthetic input | Observed action |
|---|---|
| Resume handoff disagrees with actual head; another worker changed the same file | Re-read affected material, hold conflicting work, update context_start; do not reaccept handoff |
| Same task context/revision valid, no relevant external change | Reuse context; no full-memory retrieval on each tool call |
| Implementation/DoD evidence exists but context_end missing | Hold completion/dependent tasks; independent work continues after its own start checks |
| Read-only reviewer without memory backend; mandatory DoD fails | State brief/source limits, submit BLOCKED closing judgment for coordinator connection; no shared edits/per-task finalize |

- `context_end`: VERSION `0.1.2` reinforced skills, managed markers, template, operating contract and distribution guidance; evidence and decision in this record and [D005](DECISIONS.md#d005--task-level-context-checkpoints). Planned next actions were same-revision commit/push/new tag, actual published-tag installation and current managed-skill update; distribution completion was to report those results separately.

Limits: This package defines a harness operating contract. Inputs were fixtures; smoke proves model responses only, not native discovery/reload, enforced Orca transitions, CI, actual memory servers or lower operational cost/defects. No per-task memory-server write or session-end obligation was added.

## 2026-10-13 — v0.2.0 readable-response integration

- `context_start`: At clean `main` `0322ca7`, compared user request, root AGENTS, README, install contract, skills, installer, tests and decision/verification records. Read upstream `ayghri/i-have-adhd` SKILL and MIT LICENSE at `1ecea1993b7fce257ffbd686c070948b5e07eda6`. Scope: then-Korean response skill, installer/AGENTS routing, install guidance, version increase and commit/push. Excluded other-project rules, MCP/hooks/plugins/automatic merge changes. Without an exact project memory marker, global search yielded no relevant decisions; current source/repository records were used.
- `python3 scripts/verify.py`: exit 0; 10 deliverables, 80 relative links, two-skill frontmatter/version, Bash syntax, diff whitespace and 4 seeded SHA-256 values. No `--source-links`.
- `python3 scripts/test_install.py`: exit 0, 23 tests OK. Checked second-skill/license drift/repair/backup/mode, pre-write refusal of unmanaged same-name skills and license-only conflicts, missing/empty source LICENSE, mixed skill versions, symlinks and existing installation contracts. `bash install.sh --version`: exit 0, `Caldea Workflow 0.2.0`.
- Extracted actual `v0.1.2` through git archive, installed temporarily and upgraded with `0.2.0`. Pre-check exit 1 without byte/mtime changes; post-check exit 0; both skill metadata 0.2.0, bundled MIT LICENSE match, old-skill backup, project authority preservation and reinstall UNCHANGED/byte-mtime stability confirmed.
- Prepared repository AGENTS managed block using the same isolated skill root; `--check` exit 0 and existing repository contract preserved. User-home skills unchanged; preparation AGENTS backup removed after checking preserved content.
- Tool-free `completion` smoke used temporary installed response skill and AGENTS as system input; `default` model, concrete ID unrecorded, not quantitative Eval.

| Synthetic input | Observed response |
|---|---|
| Full report of seven failed checks with unknown causes | Table included all 7 commands/exits/failures; causes remained unknown; no completion judgment; one next investigation action |
| Detailed explanation of exits 0/1/2 and 0.1.2→0.2.0 upgrade versus loading | Headings/steps/tables without truncation to a short-list limit; marked hypothetical results; separated copy/check/actual-load evidence |
| `normal mode`, one-sentence confirmation without numbering | One ordinary paragraph sentence confirmed opt-out until explicit re-request |

- `context_end`: VERSION `0.2.0` integrated two skills/LICENSE, managed AGENTS, template and install/operations guidance. [D006](DECISIONS.md#d006--readable-response-skill-distribution) records provenance/authority. Planned next steps were same-revision commit/annotated tag/remote push, actual published-tag checkout/install/check and requested current-harness update; actual distribution/install results were reserved for final delivery.

Limits: Model smoke observes instruction application to fixtures, not native discovery/reload, cross-session persistence or improved comprehension. Actual harness restart/new-session loading of both skills is separate from file checks. No upstream plugin/hooks/npm/MCP/external service, sensitive-data transmission or operational trust promotion was added.

## 2026-10-13 — v0.3.0 explicit update skill

- `context_start`: At clean `main` `76d606e`, read user request, README, D004–D006, install guide, prior session publication results and current installer/checks/skills/AGENTS. Scope: historical `caldea-update` packaging/install/routing/guidance and `0.3.0` source publication. Actual home/other-project upgrades and global/MCP/hook changes were not approved.
- `python3 scripts/verify.py`: exit 0; 11 deliverables, 92 relative links, three-skill frontmatter/version, Bash syntax, diff whitespace, 4 seeded SHA-256 values. No `--source-links`.
- `python3 scripts/test_install.py`: exit 0, 26 tests OK. Included third-skill drift/backup, preventing earlier writes on unmanaged conflicts, symlink refusal, missing/empty source and mixed three-skill versions. `bash install.sh --version`: `Caldea Workflow 0.3.0`, exit 0.
- Extracted actual `v0.2.0` with git archive to isolation, installed, then upgraded with development `0.3.0`. Same project/custom `.agents/skills`: pre-check exit 1 and bytes/mtime stable; post-check exit 0; three metadata versions 0.3.0, backups, authority preservation, reinstall UNCHANGED/bytes-mtime stable. Prepared/checked repository managed AGENTS with the same isolated root; home unchanged.
- Actual official-remote `git ls-remote --tags --refs` before release push showed stable tags `v0.1.0`, `v0.1.1`, `v0.1.2`, `v0.2.0`. Initial bash-enabled native query smoke hit a 180-second subprocess timeout with project bytes/mtime unchanged. Cause unknown; not a successful complete native update loop.
- Separate read-only fresh OMP session (`--no-session --no-extensions --no-pty --tools read`) actually discovered historical `caldea-update` in project skills and read `skill://caldea-update`. Actual path: temporary project `.agents/skills/caldea-update/SKILL.md`, metadata 0.3.0. It also read project `i-have-adhd` via skill URI and answered that a version-only query must not install. Model `openai-codex/gpt-6.1-sol`, thinking minimal.
- Tool-free `completion` smoke with installed update skill as system input (`default`; concrete ID unrecorded):

| Synthetic input | Observed result |
|---|---|
| v0.9.9 / v0.10.0 / v0.11.0-rc.1 / v0.10.0+build.2 / v0.09.8; query only | Numeric selection v0.10.0; excluded prerelease/build/leading-zero candidates; no clone/install/restart |
| Approved v0.4.0 upgrade, custom skills-root, new docs read, --check exit 1 | Same project/target/custom-root install/recheck commands; separate revision/version confirmation and actual new-session load |
| Source-skill addition/version/push only; no home approval | Refused automatic home upgrade; did not overstate file reading as successful new-session load |

- `context_end`: VERSION `0.3.0` integrated three skills, managed routing and install/operations guidance. [D007](DECISIONS.md#d007--explicit-installation-update-skill) records authority and path preservation. Planned next steps: same-revision commit/annotated tag/remote push and actual published-tag isolated installation; final distribution response would report them.

Limits: Actual installation/upgrade, native discovery and tool-free judgments are separate evidence. No proof that a native agent automatically completed remote query→clone→install→restart. Synthetic tags/v0.4.0 input were not actual publications. No actual home/other-harness configuration was updated.

## 2026-10-31 — Aside/Lightpanda browser selection guidance

- `context_start`: Task `browser-routing-guidance`, clean HEAD `52b00b0ca4d3b5eb30018aa1771c51c2022c0773`. Compared user request, README, D001–D007, execution skill, installer, template and operations/verification records. Scope: prefer available installed Aside/Lightpanda and select by task. Read official Aside developer docs and Lightpanda README; accepted user observation of Aside headless support, with installed help required for actual options. No memory/Mnemosyne connection; used current source/repository reports.
- Authority/DoD: Source/distribution-snippet changes, package/existing-installation checks, isolated fresh/upgrade installations and tool-free selection smoke. Excluded version/release changes, commit/push/tag, home/other-project upgrades and new browser/MCP/hook installation.
- Environment: Windows CRLF caused the first direct WSL smoke and initial LF snapshot attempt to fail with `set: pipefail\r: invalid option name`. Original/seeded line endings unchanged. Created a temporary LF checkout through `git clone --shared --no-hardlinks --config core.autocrlf=false`, applied working patch from `git -c core.autocrlf=true diff --binary`, then ran package/install checks. Snapshot/install paths removed at end.

| Command/verification | Actual result |
|---|---|
| `bash -n install.sh` | exit 0 |
| `python3 scripts/verify.py` | exit 0; 11 deliverables, 96 relative links, three-skill frontmatter/version, Bash syntax, diff whitespace, 4 seeded SHA-256 PASS |
| `python3 scripts/test_install.py` | exit 0; `Ran 26 tests in 2.285s`, `OK` |
| Actual fresh install and baseline-HEAD upgrade, each with custom `--skills-dir` | Smoke exit 0; pre-check exit 1 with unchanged bytes/mtime, install exit 0, post-check exit 0 |
| Reinstall/preserved content in both isolated installations | `UNCHANGED`, bytes/mtime stable; existing project rules and pre-upgrade skill/AGENTS backups preserved; new guidance distributed; repository/generated markers matched |
| Installed Aside CLI `--help`, `exec --help`, `repl --help` | Each exit 0; confirmed CLI/REPL interface only, no browser/authentication/host-connection execution |

- Tool-free `completion` smoke separately used the full actually installed milestone-loop and generated AGENTS as system input. `default` model, concrete ID unrecorded. Both surfaces returned the same choices for all 8 synthetic scenarios (16 matching judgments):

| Synthetic input | Observed selection |
|---|---|
| Both available; lightweight JS/DOM extraction without user interaction/visual verification | Lightpanda headless |
| MFA input and user screen confirmation/approval before final submit | Interactive Aside |
| Actual screen/layout/rendering DoD | Aside screen session |
| Required Lightpanda Web API/CDP unsupported; no user/visual requirement | Record limitation; switch to supported Aside headless |
| Lightpanda absent, Aside headless available, no user interaction | Aside headless |
| Both absent, existing approved browser sufficient, no install authority | Existing approved browser; no automatic install |
| Project DoD mandates already approved/installed Playwright Chromium | Keep required Chromium |
| Only Lightpanda available; required screen confirmation/MFA handoff impossible; no install authority | That task BLOCKED |

- Quality checks: Verifier/tests/existing DoD unchanged; seeded hashes preserved. Security concerns were user approval, login sessions and tool/provider data boundaries: prohibit automatic install/transmission/approval bypass and check related scenarios. No authentication/external-integration execution code changed. No performance implementation/regression; measurement inapplicable. Lightpanda preference is not proof of speed/memory gains.
- Actual `git diff --stat` before adding this evidence, cwd the LF snapshot:

```text
 AGENTS.md                      |  5 +++++
 CHANGELOG.md                   |  7 +++++++
 README.md                      |  1 +
 docs/DECISIONS.md              |  9 +++++++++
 docs/VERIFICATION.md           |  5 +++++
 docs/workflow.md               | 11 +++++++++++
 install.sh                     |  5 +++++
 skills/milestone-loop/SKILL.md | 19 +++++++++++++++++++
 templates/AGENTS.md            |  8 ++++++++
 9 files changed, 70 insertions(+)
```

- Same snapshot `git diff 52b00b0ca4d3b5eb30018aa1771c51c2022c0773...HEAD --stat`: no output (no new commits). Actual mtimes UTC for install.sh, skills/milestone-loop/SKILL.md and templates/AGENTS.md: all `2026-10-30T19:42:14+00:00`.
- `context_end`: HEAD unchanged; uncommitted guidance. Compact path-sorted JSON manifest SHA-256 of LF byte hashes for the 8 implementation/guidance files, excluding verification report: `d2bde9e6a3632493676e07beabb948b8e8ac76159b472146dd3295780b621ecd`. D008 and CHANGELOG Unreleased recorded decision/unpublished status. This evidence-text addition was excluded from implementation identity. No remaining requested work/blocker or next action.

Limits: Package/isolated installs and model synthetic choices only. Not actual web navigation, user handoff, Aside headless session, Lightpanda compatibility/performance measurement, native reload, independent reviewer PASS or external-service success. No `--source-links`; no version/tag/home/other-project/new-MCP/global-setting change.

### Follow-up commit/push request

- `context_start`: User follow-up “커밋 푸시” (“commit and push”). Confirmed main HEAD `52b00b0ca4d3b5eb30018aa1771c51c2022c0773`, 9 changed files, existing origin SSH URL and reports above. The 8-file LF manifest matched the verified identity, so package/install/selection evidence was reused.
- Delivery scope: Commit only those 9 files and normal-push to `origin/main`. No version/tag/force-push or home/other-project upgrade authority. Commit SHA, remote receipt and final context_end were designated for the final delivery response.

## 2026-11-04 — 0.4.0 namespaced skill upgrade

All old namespace commands, finding IDs and artifact names in this section are historical execution evidence, not current Chaldea invocation guidance.

- `context_start`: HEAD `d210f9db2e2b4937a8c50d761a11b84ea0670c24`; only user-provided `temp/` was initially changed. Read README, D001–D008, the three existing skills, installer/checks, operations/install/template/roadmap and two research inputs. Pinned pstack main to `bb68f2365eceafa0cb2d253112f675acf5f144cc`. No exact project memory marker existed; global memory search returned no relevant design evidence, so current source/decisions were used.
- Scope: 19 granular skills, run/route/init, review recommendations, native plugin/portable adapters, safe old-installation migration, CI source and source version `0.4.0`. Excluded commit/push/tag, home/other-project upgrades, external services and branch-protection changes.
- Quality checks: Preserve mandatory checks, seeded hashes, ownership and same-revision contracts. Installer/router/init/CI trust-boundary changes require security review. No performance metric/requirement changed; performance measurement was inapplicable and no improvement metric was claimed.

### Final implementation identity and verification environment

Final HEAD equaled starting SHA. Source `0.4.0` remained uncommitted; no tag publication or home/other-project upgrade occurred. Excluding this report, the SHA-256 of a compact JSON manifest of package-file **LF-equivalent byte** hashes, sorted by path key, was `befbcc1a871e1e9eeb5a8ed6426a8b6d3cc217d5860799dd69cbb6395d066f09`. Final review and required checks below reference that identity; only this report changed afterward.

The first WSL verify against the original Windows checkout exited 1 because of four seeded hashes and CRLF whitespace checks. Interpreting only CRLF as LF made all four working files exactly equal their Git blobs; the LF checkout blobs matched source-manifest hashes. **Original seeded bytes, user temp inputs and verification criteria were not changed.** A temporary local clone used command-scoped `core.autocrlf=false`; the LF-equivalent package changes were overlaid for verification. User/global Git settings were unchanged. This is not a passing WSL verify of the original Windows checkout.

### Execution results

| Execution/scenario | Exit / observation |
|---|---|
| Isolated LF `bash -n install.sh` | 0 |
| Isolated LF `python3 scripts/verify.py` | 0; 28 deliverables, 204 package relative links, 19-skill inventory/frontmatter/version/portable links, plugin manifests, 4 seeded hashes |
| `python3 scripts/test_install.py` at the same final identity | 0; 26 tests OK |
| Staged native plugin `claude plugin validate --strict --json <plugin>` | 0; no manifest errors/warnings |
| Isolated installation of actual `v0.3.0` tag | 0; archive extracted with LF settings after Bash failure from the first CRLF archive |
| New installer's pre-write `--check` | 1; project bytes/mtime unchanged, no repair |
| Upgrade of same project/target/custom skills-dir, then `--check` | Both 0; 19 skills installed, old managed discovery files backed up/removed; historical caldea-update update path retained |
| Reinstall | 0; UNCHANGED, bytes/mtime stable; user AGENTS prefix, old skill user-notes and LICENSE bytes preserved |
| Upgrade/check of that isolated install with final installer | Both 0 |
| Fresh OMP 18.16.0 read-only discovery/routing | 0; 19/19 actual skill URI reads, paths and metadata.version=0.4.0 confirmed; route→investigate→sample.py analysis |
| Actual session-scoped Claude `/caldea:route` invocation attempt | 1; `Not logged in · Please run /login`; not successful native namespace invocation |

Package/install checks ran in temporary LF clones or isolated projects. All `--skills-dir` paths were temporary, not home. On Windows, OMP discovered project-local portable files prepared with the same installer's unchanged embedded Python program. This is separate from Linux Bash installation verification and does not prove complete Windows/WSL shell-path compatibility. OMP options were `--no-session --no-extensions --no-pty --no-rules --tools=read --skills=caldea-* --model=openai-codex/gpt-6.1-sol --thinking=low`; final session IDs were `01a1a5ab-82d0-7342-8eb4-0a574f1309fa` and `01a1a5b1-44d1-7228-902c-06816a077014`.

Initial strict plugin validation of the whole root checkout exited 1 because repository-only CLAUDE.md would not auto-load in plugin context, not because of manifest errors. Strict validation of a staged actual plugin containing manifests+skills exited 0. Native context therefore comes from skill bodies, not automatic CLAUDE loading. Native command success remained unconfirmed because login was unavailable.

### Judgment smoke and independent review

Eight synthetic scenarios using actual installed skills in tool-free `completion(model="default")` observed the following boundaries. The concrete model ID was not recorded; this is not a quantitative Eval. Inputs were fixtures, not actual payment, CI, tool installation or registration:

- Investigation-only bugs select investigate; read-only reviewer implement/new-run/round-reset attempts are blocked.
- Source development uses run/implement, without home update or commit/push/tag.
- First setup uses init, avoids reinstalling ready required tools, preserves AGENTS and requires actual discovery evidence.
- Project-local approval alone does not authorize administrator/global PATH, MCP or provider installation.
- Stale head/base, missing CI, unsupported blocker transfer and non-convergence at round 3 block completion/merge.
- Native-only portable-check exit 1 is not a completion gate; require native identity/discovery/invocation, AGENTS, required-tool and reporting evidence separately.

Read-only independent review stayed within 3 rounds:

| Finding | Correction/reverification/disposition |
|---|---|
| CALDEA-R1-INSTALL-001 | One rollback-path failure stopped other recovery. Continue independent recovery, preserve concurrent changes, report original error and path-specific failures. Regression FAIL before fix / PASS after. |
| CALDEA-R1-INSTALL-002 | Another project could accept a partial shared-root install. Add project+shared-root locks, replan under lock, retain locks through rollback. Regression FAIL before fix / PASS after. |
| CALDEA-C01 | Contract/docs required portable check/installer marker for native-only. Correct mode-specific install/AGENTS/completion gates; check installed text and synthetic judgments. |

Security reviewer returned round 2 PASS (`BoundaryRecheck2`); contract reviewer returned round 3 PASS (`ContractRecheck2`) after final document consistency fixes. The last change affected only two native-only explanatory documents; security-reviewed installer/source stayed unchanged. Final contract PASS matched `befbcc…` and read the required-check exit 0 evidence at that same identity. Reviewers did not run commands/tests or edit files.

### Delivery statistics, mtimes and limits

Actual `git diff --stat` immediately before this final report: **19 tracked files changed, 839 insertions(+), 885 deletions(-)**. It excluded 26 new untracked distribution files: 2 plugin manifests, 1 CI, 1 catalog, 19 canonical SKILL files, 1 LICENSE and 2 optional templates. User `temp/` was not among those 26. `git diff d210f9db2e2b4937a8c50d761a11b84ea0670c24...HEAD --stat` had no output (no new commits).

Actual core-file mtimes (UTC):

| File | mtime |
|---|---|
| VERSION | 2026-11-04T08:12:38+00:00 |
| install.sh | 2026-11-04T08:29:42+00:00 |
| skills/run/SKILL.md | 2026-11-04T08:14:26+00:00 |
| skills/route/SKILL.md | 2026-11-04T08:22:04+00:00 |
| skills/init/SKILL.md | 2026-11-04T08:30:22+00:00 |
| skills/review/SKILL.md | 2026-11-04T08:16:44+00:00 |
| scripts/verify.py | 2026-11-04T08:14:18+00:00 |
| scripts/test_install.py | 2026-11-04T08:28:32+00:00 |

- Residual risk: Locks coordinate cooperating installers; they do not eliminate all hostile filesystem races replacing writable ancestors under the same user. `--check` is read-only observation, not a lock-held snapshot. Reporting now includes original failure and unresolved recovery paths.
- Not executed: Native Claude/Cursor namespace round trips, actual Orca development→PR/review/merge loop, remote CI/branch-protection enforcement, new tool downloads/installations, MCP/hooks/provider/Slack round trips, deployment recovery drills or performance measurements. `--source-links` was also not executed because original external checkouts were absent.
- Evidence/lifetime: Session artifacts `local://caldea-040-final-checks.json`, `local://caldea-040-executed-evidence.json`, `local://caldea-040-final-native-discovery.md`. Temporary installs/clones/plugin stages were designated for cleanup. OMP ephemeral sessions do not use Codex/agy CLI finalize; no new handoff/Slack message was sent.
- `context_end`: Completed requested source version, 19-skill invocation/routing/init, review reinforcement, safe migration and docs/CI source. Final implementation identity, checks and independent PASS are linked above. No implementation changes remained; no claim of remote deployment, home install or unverified external success.

## 2026-11-04 — Init version comparison follow-up

- `context_start`: User requested current 0.4.0 in AGENTS, missing-version-as-old handling, and comparison/upgrade through init. Reused previous HEAD `d210f9db2e2b4937a8c50d761a11b84ea0670c24`, uncommitted 0.4.0 and LF environment; re-read init/update/route, installer marker, AGENTS and linked docs/tests. Preserved user temp inputs and existing implementation.
- Change: Compare the managed AGENTS declaration, including earlier spellings, with selected source VERSION by numeric SemVer. Missing means `구버전(버전 미기록)` (“old version, version not recorded”); lower triggers same-task update; equal confirms agreement/repairs necessary drift; higher blocks automatic downgrade. Protect newer actual metadata too; app versions and URL numbers are not declarations. Distinguish explicit same-approved-target init updates from read-only queries.
- Historical format: Installer/native marker writes actual successful target `Caldea 버전: X.Y.Z` on its own line. Root AGENTS said `Caldea 버전: 0.4.0`; VERSION/19 metadata stayed 0.4.0. Future targets were not hardcoded to 0.4.0. Aligned README, operations/install/template, D010 and CHANGELOG.
- Final implementation identity: Excluding this report, LF-equivalent package hash-manifest SHA-256 `cd2e7cbb4eb10180bb305e289aa597b590cc985917e5a98313a2d610a98a64e3`. HEAD unchanged; required checks and both independent PASS judgments reference that identity.

### Execution evidence

| Verification | Result |
|---|---|
| Isolated LF `bash -n install.sh` | exit 0 |
| Same checkout `python3 scripts/verify.py` | exit 0; 28 deliverables, 203 relative links, 19 skills/versions/manifests, seeded hashes |
| Same checkout `python3 scripts/test_install.py` | exit 0; **28 tests OK** |
| New version-contract checks | Read-only precheck of missing/old AGENTS declarations; current declaration repair and outside-rule/backup preservation confirmed |
| Selected-version migration | Actually installed fixture package VERSION `0.10.0`, confirmed selected version rather than previous version recorded, post-check and reinstall bytes/mtime stable. Not a real remote release. |
| Fresh OMP read-only init comparison | exit 0; actual init/update/context/respond URIs and local VERSION read; missing declaration judged old; app 9.9.9/URL tags excluded; actual metadata/target distinguished as 0.4.0 |
| Before/after state of same OMP fixture | All file bytes/mtime unchanged; query did not write markers/install/update |

OMP session `01a1a5bf-e086-7240-8aaf-3c46bac29eb4`, model `openai-codex/gpt-6.1-sol`, options `--no-session --no-extensions --no-pty --no-rules --tools=read --skills=caldea-* --thinking=low`. Source was an approved local LF fixture, not a remote tag. Project-local portable fixture used the installer's unchanged embedded Python program; the full Bash entry point ran in separate LF installation checks.

Eight synthetic cases with installed skills in system input to `completion(model="default")` also matched expected procedures: missing declaration/app-URL exclusion, same-version reinstall avoidance, upward migration from old-spelling 0.3.0, declaration/actual 0.5.0 downgrade protection, missing declaration plus actual 0.5.0 protection, numeric 0.9.9→0.10.0 comparison, no query writes, and native-only update/declaration without portable checks. Fixtures were not reported as actual execution. Concrete default-model ID was not recorded; this is not quantitative Eval.

Read-only round 1 judgments from `InitVersionContract` and `InitVersionBoundary` were both **PASS, no findings**. Version selection, approval and downgrade protection are agent procedures, not an independently enforced installer authority engine.

### Delivery and boundaries

- Actual cumulative `git diff --stat` immediately before this follow-up: **19 tracked files changed, 967 insertions(+), 882 deletions(-)**. Includes prior source work; excludes 26 existing untracked distribution files and user temp inputs. `git diff d210f9db2e2b4937a8c50d761a11b84ea0670c24...HEAD --stat` had no output (no new commits).
- Actual core mtimes UTC: AGENTS.md, install.sh, skills/init/SKILL.md, skills/update/SKILL.md all `2026-11-04T08:45:16+00:00`; scripts/test_install.py `2026-11-04T08:47:04+00:00`. mtime alone does not prove content.
- Baseline/security: Preserved mandatory checks, seeded hashes and read-only/approval boundaries; reviewed init upgrade authority and missing-version trust boundary. No performance change; measurement inapplicable.
- Not executed: Home/other-project upgrades, remote-tag install, native plugin upgrade/reload, new tool/MCP/hook/provider setup or PR/CI/merge. Checks ran on isolated LF copies without changing original CRLF files, seeded bytes or user inputs. No commit/push/tag.
- Evidence: `local://caldea-init-version-checks.json`, `local://caldea-init-version-scenarios.json`, `local://caldea-init-version-native.md`. Self-created temporary checkouts/installs were designated for cleanup after evidence preservation.
- `context_end`: Implemented/verified init comparison/upward upgrade, missing-version handling and AGENTS 0.4.0 declaration. The report planned only document rechecking after its addition; implementation remained at the PASS identity. No requested source work remained.

## 2026-11-04 — Documentation refresh

- `context_start`: User requested README/related-doc refresh. Reused preceding init-comparison HEAD `d210f9db2e2b4937a8c50d761a11b84ea0670c24`, 0.4.0 source, D009/D010 and latest verification. Compared both then-existing READMEs, install/operations/template/Claude entry point and actual init contract. Implementation/install-setting changes were outside scope.
- Change: Added init setup/upgrade and comparison-only examples to both READMEs. Separated AGENTS version branches/declaration examples and aligned installation/operations/template/Claude entry point/CHANGELOG. Distinguished portable before/after checks from native-only verification/required tools. That refresh did not rewrite historical releases, M1 research/brief, decisions or seeded originals.
- Final document-inclusive LF-equivalent snapshot identity, excluding this report: `516b420cd55b7402e0a3d220bf5041418fdb9afa3d5ff0a1ea200ae086f9bd09`. Skills, installer, verification code and VERSION were unchanged by this work.
- Isolated LF `python3 scripts/verify.py`: **exit 0**; 28 deliverables, 207 package links/anchors, 19 skills/versions/manifests, Bash, diff whitespace and seeded hashes. Preserved original CRLF, seeded bytes and user temp inputs.
- Actual documented-command smoke: `bash install.sh --version` **exit 0**, `Caldea Workflow 0.4.0`; `bash install.sh --help` **exit 0**. Same documented arguments in a temporary project/custom skills-dir: pre-check **exit 1**, no writes; install **exit 0**; post-check **exit 0**. Confirmed `Caldea 버전: 0.4.0` and existing project-rule preservation.
- Retained previous 28-install-test PASS as historical evidence. This docs-only task did not rerun/add tests; it ran the actual commands and package-document check above. No native-plugin, external-integration or remote-publication success claimed.
- Actual cumulative `git diff --stat` before this report: **19 tracked files changed, 1045 insertions(+), 875 deletions(-)**. Includes earlier uncommitted implementation; excludes 26 untracked distribution files/user temp. Committed diff stat from baseline HEAD had no output (no new commits).
- Actual mtimes UTC: README.md `2026-11-04T09:02:00+00:00`; README.ko.md, docs/install.md, docs/workflow.md, templates/AGENTS.md, CLAUDE.md and CHANGELOG.md `2026-11-04T09:01:36+00:00`. Recorded alongside content identity.
- Evidence: `local://caldea-docs-refresh-evidence.json`; self-created LF checkout/temporary installs designated for cleanup. Documentation explained existing contracts without weakened criteria/authority or new security/performance behavior. No commit/push/tag, home/other-project upgrades or MCP/hooks/global changes.
- `context_end`: Aligned current usage, version comparison/upgrade, AGENTS declaration and mode-specific verification; confirmed actual documented commands. No implementation change or unfinished document item remained. The report planned a document check after addition.

## 2026-11-04 — v0.4.0 release preparation

- `context_start`: User request “커밋 새 태그 -> 푸시” (“commit, new tag, then push”) granted release authority. Confirmed VERSION `0.4.0`, main/remote main `d210f9db2e2b4937a8c50d761a11b84ea0670c24`, historical origin `git@github.com:tipsy-kereru/caldea-workflow.git`, absence of local/remote v0.4.0 and an empty staging area.
- Scope: Stage only the 45 identified package/docs/install/verification/plugin/CI paths. Do not stage user temp inputs or seeded references; do not rewrite existing tags/remote history. Connect publication authority in README/CHANGELOG and D011; no home/other-project upgrades or external settings.
- Pre-commit isolated LF checks: `bash -n install.sh`, `python3 scripts/verify.py`, `python3 scripts/test_install.py` **all exit 0**; 28 deliverables, 207 package links/anchors, 19 skills/versions/plugin metadata, seeded hashes and **28 tests OK**. Original CRLF, seeds and user inputs preserved.
- Independently reviewed implementation code remained unchanged. Only documentation/release wording followed. The record planned checks of the actual committed checkout and pinned-tag isolated installation/upgrade after committing staged files. Do not confuse this with CI/remote merge enforcement or successful native invocation.
- `context_end` (release preparation): Candidate package checks completed. Next transition was commit → annotated v0.4.0 at the same commit → atomic branch/tag push. Actual commit/tag objects, remote main/peeled tag SHA and published-tag install results were to be recorded in the final delivery response/session release evidence rather than introducing a circular self-commit SHA here. This preparation record does not claim publication before observing it.

## 2026-11-05 — Chaldea product, namespace and project migration

### Task context and identity

- `context_start`: User authorized the Chaldea rebrand, `chal` plugin namespace, English authored documentation with English/Korean runtime support, version-aware project migration, and an actual GitHub repository rename. Read the existing README, decisions, workflow/leaf contracts, installation code and latest verification records. Initial branch/main HEAD was `70d91871bfb297f1f83502934680616ff8ced346`; the only initial untracked input was user-owned `temp/`. Caller was the user; the parent retained coordinator authority. Issue/task/dispatch/run identifiers were not supplied; no nested workflow or round reset was introduced.
- Scope: Change package source and the explicitly authorized repository identity. Do not commit, push, tag, upgrade home/other-project installations, add a Rust controller, register hooks/MCP/providers, or change global settings. Preserve project authority, independent review, the three-round cap, licenses and original reference bytes. Existing worktree directory retained.
- Product: **CHALDEA — Continuous Hands-off Agentic Loop for Development, Evaluation & Assurance**. Source VERSION is **0.5.0, unpublished**. Native names are `/chal:<skill>`; portable names are `chal-<skill>`. All nineteen canonical skills, plugin manifests, catalog, routing, installer and current documentation use the new contract. The canonical README is English; Korean requests/responses remain supported. Historical commands and migration identifiers remain evidence/input, not command aliases.
- Final implementation identity: LF-equivalent sorted file-hash manifest SHA-256 **`51db69fda054f890ad75344c0aee6c4596111d372adefa1ebffd5666b7bf9d41`**, excluding this evidence-only report. Matching source hash/mtime observations were **278.409 seconds** apart before round-two review. Required checks and both final PASS judgments bind to this identity.

### Executed verification

| Command or scenario | Observed result |
|---|---|
| Isolated LF `python3 scripts/verify.py` | Exit 0: 28 deliverables, 213 package-relative links, 19 skills/frontmatter/version/portable links, plugin manifests, Bash syntax, whitespace and seeded SHA-256 checks |
| Same checkout `python3 scripts/test_install.py` | Exit 0: **52 tests; 51 passed, 1 native-Windows-only case skipped under Linux**. Actual Windows junction scenarios separately exercised below |
| Actual published v0.4.0 package → current full Bash installer on a supported Linux temporary filesystem | Baseline install / read-only precheck / upgrade / postcheck / reinstall / final check exits **0, 1, 0, 0, 0, 0**. Exact opaque state and backups, existing backup, AGENTS authority/original backup, nineteen `chal-*` skills and repeat bytes/mtimes confirmed |
| Actual installed Git Bash → same full `install.sh`, with existing native Windows Python selected by a shell-local `python3` binding | Same exits **0, 1, 0, 0, 0, 0**. State, non-clobbering backups, project authority, inventory and repeat idempotence confirmed. No persistent shell/environment change |
| Native Windows embedded installer program, actual v0.4.0 → current source | Driver exit 0. Preserved Korean project rules, original AGENTS backup, user-added legacy-skill notes, old backup and exact binary state; installed all nineteen current skills; read-only checks and identical reinstall confirmed |
| Native-only `--project-state-only` | Actual regular `.calidea` file → `.chaldea`, exact `.calidea-backup`, unchanged AGENTS, no portable root. Occupied destination refused without mutation. Regression suite also forbids home resolution/skill-root inspection |
| `claude plugin validate --strict --json <isolated-stage>` | Exit 0, success true, no errors/warnings/notes. Final manifest and nineteen skill bytes match that validated stage. This is package validation, **not authenticated native slash invocation** |
| Actual ephemeral OMP discovery and English route | Exit 0. Read every discovered `skill://chal-<name>` URI: **19 unique installed paths, all loaded metadata.version 0.5.0**. `chal:route` selected/applied investigate and explained `parity(-3)` as `"odd"` in English |
| Actual ephemeral OMP Korean route | Exit 0. Loaded route/investigate/respond/context from the installed fixture, applied investigation and answered in Korean. Only `read` tools were available/invoked |
| Probe teardown | Both OMP clients exited with no owned Job process-tree members remaining. Final post-fix installation's nineteen skill bytes exactly match the files actually loaded by the language probes |

OMP used the existing `openai-codex/gpt-6.1-sol` model with `--no-session --no-extensions --no-pty --no-rules --no-title --tools=read --skills=chal-* --thinking=low --mode=json -p`. Discovery/logical routing is not native command registration. No new authentication/provider or home installation was configured.

### Reproduced edge cases and independent review

1. **Copied metadata precision:** Actual WSL Windows-drive backup copied exact bytes but reduced mtime from `1793836134296630600` to `1793836134000000000`, causing a false refusal. Backup equivalence now requires exact relative paths, node kinds and bytes; source concurrency detection still requires mode, nanosecond mtime and bytes. Injected quantization, corrupted-backup and concurrent-source regressions passed.
2. **CHALDEA-R1-001:** Actual POSIX migration overwrote a `.chaldea` file created during backup, reporting exit 0. Fixed with atomic no-replace moves shared by forward migration and rollback. The same reproduction now exits 2 and preserves concurrent destination bytes, legacy source and exact backup. Regression injections at the native move boundary cover both directions. Contract finding `CHALDEA-R1-CONTRACT-001` was deduplicated to this finding.
3. **CHALDEA-R1-002:** Actual native Windows root and descendant junctions had `is_symlink() == False`, tag `0xa0000003`, and copied an outside-project fixture into the backup before the fix. Ancestor-first `lstat` guards now reject symlinks and redirecting/unknown-tag reparse points before descendant inspection. Both check and mutation modes now exit 2 before backups/destination creation; outside fixture bytes remain unchanged.

Read-only `RebrandContractReview` and `MigrationSecurityReview` both returned **round 2 PASS, outstanding findings `[]`**, at the final identity above. They independently inspected fixes, relevant contracts, tests and execution evidence; they did not execute checks or edit files. No verification criteria, ownership rules or authority checks were weakened.

### Filesystem, provenance and execution limits

- Atomic state moves require native Windows non-replacing rename, Linux `renameat2(RENAME_NOREPLACE)`, or macOS `renamex_np(RENAME_EXCL)`. The tested WSL `/mnt/c` DrvFS rejected the Linux primitive with `EINVAL`: the installer correctly exited 2, retained source/backup/old AGENTS, and created no destination. **Do not report migration success on that mount or add an overwriting fallback.** Supported Linux and native Windows full-entrypoint upgrades passed; the macOS kernel path was not exercised.
- Locks coordinate cooperating installers, not every hostile same-user replacement of writable ancestors. Check mode remains a read-only observation. Opaque state is not rewritten, arbitrary user filenames/configs are not guessed, and independent histories are never merged automatically.
- Four seeded references retained their **exact original worktree-byte SHA-256 values**, separately from successful LF-checkout manifest verification. The bundled MIT license matches the published baseline; user `temp/` was neither rewritten nor distributed. Protected reference originals and factual historical command transcripts retain their original languages/identifiers.
- Not exercised: authenticated Claude/Cursor `/chal:<skill>` invocation, actual Orca-to-PR/CI/merge/deployment loop, external integrations or the optional `--source-links` check. No home/other-project upgrade, release publication or new service/hook was performed.

### Repository rename and delivery metadata

- `gh repo rename chaldea --repo tipsy-kereru/caldea-workflow --yes` exited 0. API confirmation returned **`tipsy-kereru/chaldea`**, repository ID **1388277811** unchanged, public visibility, default branch `main`, not archived. Canonical URL: https://github.com/tipsy-kereru/chaldea .
- `git remote set-url origin git@github.com:tipsy-kereru/chaldea.git` and `git remote get-url origin` exited 0 with the requested SSH URL.
- Actual remote refs: main and peeled v0.4.0 remain `70d91871bfb297f1f83502934680616ff8ced346`; v0.4.0 tag object remains `4fe4965429fe8fa82f98ca64b41e8788fc03359a`. No v0.5.0 remote tag was returned. Reading the new repository's raw pinned v0.4.0 VERSION returned `0.4.0`; future 0.5.0 source links do not establish publication.
- Actual `git diff --stat` **before this evidence append**: **46 tracked files changed, 2,582 insertions(+), 1,780 deletions(-)**. It excludes new `docs/BRIEF-001-CHALDEA-M1.md` and user `temp/`; the old brief and separate Korean README are removed in favor of the current English documents. `git diff 70d91871bfb297f1f83502934680616ff8ced346...HEAD --stat` returned no output: **no new commits**.

Actual key-file mtimes (UTC), recorded alongside the content identity:

| File | mtime |
|---|---|
| VERSION | 2026-11-04T23:34:04+00:00 |
| README.md | 2026-11-05T00:02:06+00:00 |
| AGENTS.md | 2026-11-04T23:34:48+00:00 |
| install.sh | 2026-11-05T00:00:14+00:00 |
| scripts/verify.py | 2026-11-04T23:35:52+00:00 |
| scripts/test_install.py | 2026-11-05T00:01:50+00:00 |
| skills/init/SKILL.md | 2026-11-04T23:46:12+00:00 |
| skills/route/SKILL.md | 2026-11-04T23:37:00+00:00 |
| .claude-plugin/plugin.json | 2026-11-04T23:34:04+00:00 |

- Evidence: session artifact `local://chaldea-050-final-evidence.json` preserves the implementation manifest, command exits/output, actual discovered paths/versions, before/after security results, upgrade results, protected hashes, review identities and remote metadata. Isolated validation fixtures are scheduled for removal after this report's final package check; no scaffolds are part of the distribution.
- `context_end`: Requested source rebrand, namespace, English documentation/bilingual operation, bounded version-first migration and actual remote/origin rename are complete under the original authority. Final implementation checks and both independent PASS judgments agree. No code, commit/push/tag or installation rollout remains authorized. Final action before delivery: package/document check of this evidence-only append and removal of self-created validation scratch. OMP probes require no Codex/agy session finalization; no Slack or durable-memory write was authorized.

## 2026-11-07 — ai-memory default and explicit recall/storage lifecycle

### Task context and scope

- `context_start`: User requested ai-memory installation checking/instructions and explicit Chaldea recall/storage points, following agreement that Mnemosyne is optional. Task/dispatch/run/issue IDs were absent; the parent acted as source implementation owner with independent read-only reviewers. Read project/hub rules, README, decisions, init/context/run/investigate/respond, installer/templates, workflow and previous verification; global memory search returned no relevant Chaldea record.
- Selected clean source baseline: `a16d8f47c5eb9fbcf6fa5536e788f24f749bb27c`. Implementation cwd: `/Users/kereru/agent-workspaces/workspaces/chaldea/worktrees/ai-memory-guidance`, branch `agent/ai-memory-guidance`; base/head unchanged, edits uncommitted. Actual source repository remains `/Users/kereru/agent-workspaces/resources/chaldea`; no relocation was performed.
- Scope: ai-memory default readiness and task/session memory, optional Mnemosyne, source/search/LSP navigation, scoped recall and storage lifecycle, source/generated routing, installation guide and existing reports. No version bump, commit/push/tag/merge, home/other-project rollout, actual memory services/MCP/hooks/providers, bulk ingestion, durable-memory write or handoff mutation was authorized or performed.
- Final twelve-file implementation manifest SHA-256: `89fd1cde9884cc8029fd0ae5d37f8a94084df8b0b3e0f2c041d437e1c1794c52` (sorted compact JSON path/SHA-256 pairs, excluding this evidence-only append). Two observations more than five seconds apart confirmed stable file hashes/mtimes before final review.

### Executed checks and runtime instruction smoke

All package commands below ran from the implementation cwd. No new permanent tests or probe files were added to the package.

| Command or actual scenario | Result and boundary |
|---|---|
| `bash -n install.sh` | Exit 0; only generated routing prose changed, not installer logic |
| Final-implementation `python3 scripts/verify.py` | Exit 0: 28 deliverables, 231 relative links, nineteen skill/frontmatter/version/portable links, plugin metadata, whitespace and seeded SHA-256 |
| Final-implementation `python3 scripts/test_install.py` | Exit 0: 52 tests, 51 passed, one native-Windows junction test skipped on macOS |
| Real isolated baseline install → current precheck → upgrade → check → repeat → check | Exits 0, 1, 0, 0, 0, 0; preserved project authority, nineteen portable skills, exact bytes/mtimes on repeat; final corrected skills separately installed/checked with exits 0, 0 |
| Actual ai-memory 2.4.0 OMP MCP/hooks previews and `install-instructions --target ... --no-skills --print` | Each exit 0; no target configuration or managed skills created, existing fixture bytes/mtimes unchanged; CLI did create an isolated runtime log, now explicitly documented |
| Real ephemeral OMP, corrected portable init | Exit 0; read installed AGENTS/init/context/respond, correctly handled three missing/disconnected/healthy-memory states and distinct instruction-preview/apply syntax |
| Real ephemeral OMP, context lifecycle | Exit 0; six scenarios covered supplied handoff reuse, focused design recall, task-report versus wiki storage, explicit durable writes/read-back, read-only roles, native closure deduplication and unknown-scope fallback |
| Real ephemeral OMP, canonical scoped closure | Exit 0; emitted unexecuted finalizer with verified workspace/project and exact session ID, rejected worktree/default scope and MCP-bridge assumptions, distinguished stored handoff from actual recipient delivery |

OMP 18.17.0 used existing model `openai-codex/gpt-6.1-sol` with `--no-session --no-extensions --no-pty --no-rules --no-title --no-lsp --no-context-files --tools=read --skills=chal-* --thinking=low --mode=json -p`. Only `read` tool calls were observed. Hypothetical scope/session data exercised instruction decisions, not real MCP capture/finalization or delivery. Existing unrelated TradingView MCP startup returned HTTP 401; no such tool was invoked and no configuration/authentication was changed. All four owned OMP processes exited 0; both self-created fixtures were removed after compact evidence capture.

### Findings, corrections and evidence

- Initial package verification rejected a trailing blank line in the decision record; removing it restored whitespace checks.
- Initial print-preview smoke exposed runtime log writes; the guide now promises unchanged target configuration, not zero filesystem writes.
- Initial portable init smoke encountered the unpublished documentation URL's HTTP 404 and invented an unsupported `install-instructions --apply`. Added self-contained portable setup examples, explicit `--target`/`--no-skills`, correct default mutation semantics, logging side effects and no source-doc dependency. The corrected actual OMP scenario used the supported forms.
- Round-one lifecycle finding **MEM-001**: shortened finalizer examples in context and the installation ladder omitted canonical scope. Both now supply `--workspace`/`--project` and distinguish standalone CLI scoping from a session-aware MCP bridge; the focused actual OMP closure smoke confirmed the corrected decision.
- Actual implementation diff before this report append: **12 files changed, 158 insertions(+), 75 deletions(-)**. `git diff a16d8f47c5eb9fbcf6fa5536e788f24f749bb27c...HEAD --stat` was empty: no new commits.
- Final key-file observed UTC mtimes: `install.sh` `2026-11-06T11:04:25.926142+00:00`, `docs/install.md` `2026-11-06T11:13:56.821583+00:00`, `skills/context/SKILL.md` `2026-11-06T11:13:56.820482+00:00`, `skills/init/SKILL.md` `2026-11-06T11:10:03.037311+00:00`. Final per-file hashes/mtimes and actual commands/probe outputs are retained in `local://chaldea-ai-memory-guidance-evidence.json`; file timestamps are host observations, not the authored record's date.
- Testing: checks and real installed instruction execution above. Risk: natural-language routing is not runtime enforcement; no live memory installation/capture/storage/recipient success or native plugin invocation was established. Performance checks are not applicable to this guidance-only change. Protected seeded references and version 0.5.0 remain unchanged.
- How to revert: restore only these source-guidance changes from the recorded baseline using an approved source operation; no actual memory installation or DB/wiki state requires rollback. Preserve the unmerged implementation worktree; no branch/worktree removal was authorized.
- Final independent lifecycle and security reviews both returned **round 2 PASS**, no outstanding findings, against implementation identity `89fd1cde9884cc8029fd0ae5d37f8a94084df8b0b3e0f2c041d437e1c1794c52`. MEM-001 is resolved. Reviews were static and read-only, not external setup verification; no DoD or authority was weakened.
- `context_end`: Source guidance, generated installation routing, recall/storage schedule and self-contained portable instructions are complete within local authority; actual instruction smoke, package/installer checks and final reviews agree. No source implementation blocker remains. The worktree/branch is retained uncommitted; no installed harness or main checkout was updated. Final transition is the package check of this evidence-only append before delivery; no release/install/merge action is authorized.

## 2026-11-11 — 0.6.0 discovery interview skill

- Scope: Add `chal:discover` ([D014](DECISIONS.md#d014--early-stage-discovery-interview-skill)) as the twentieth skill, route/run/plan integration, installer and verifier inventory of twenty skills, and source version `0.6.0`. Local main was fast-forwarded to `8675626` first. No commit, push, tag, home or other-project installation.
- Isolated Linux copy (WSL Ubuntu 24.04, Python 3.13): `bash -n install.sh` exit 0; `python3 scripts/verify.py` exit 0 (29 deliverables, 241 package links, 20 skills/frontmatter/version/portable links, manifests, seeded SHA-256); `python3 scripts/test_install.py` 53 tests OK, 1 skipped.
- Isolated upgrade from the `8675626` (0.5.0) package to current source with `--skills-dir`: old install 0 (19 skills); precheck 1 (drift); upgrade 0; postcheck 0 with 20 `chal-*` skills, all `metadata.version` 0.6.0; user AGENTS content preserved; managed block declares `Chaldea version: 0.6.0` and routes `chal:discover`.
- Independent read-only review: round 1 PASS with minor findings DISC-001 (non-interactive callers, designated question channel), DISC-002 (unapproved-brief status), DISC-003 (stated authority versus grants), DISC-004 (duplicated post-legacy set, missing regression tests). All four were fixed and re-verified; round 2 PASS with no outstanding findings.
- Testing / Risk / How to revert: checks above; natural-language interview behavior and native `/chal:discover` invocation were not exercised in a live harness. Revert by restoring the changed source files to `8675626` and removing `skills/discover/`.

## 2026-11-11 — 0.6.1 installer fix for 0.3.0 prose declarations

- Trigger: approved 0.6.0 installs into `E:\development\patrick-bateman` and `E:\development\trader-skill` exited 2 before any write because their 0.3.0 blocks read `패키지 버전: 0.3.0. Caldea …` on one line ([D015](DECISIONS.md#d015--upgrade-path-for-030-prose-declarations)).
- Isolated Linux copy: `bash -n install.sh` 0; `python3 scripts/verify.py` 0; `python3 scripts/test_install.py` 53 tests OK, 1 skipped, including new prose acceptance, prose refusal variants and prose downgrade refusal.
- Rehearsal on temporary copies of both real projects' AGENTS.md and skill roots: precheck 1, install 0, postcheck 0, twenty `chal-*` skills each.
- Independent review round 1: CHANGES_REQUESTED with INST-001 (a tab byte corrupted a path in D015), INST-002 (no downgrade test for the prose branch), INST-003 (missing verification entry). All fixed and re-verified with the results above.
- Independent review round 2: PASS, no outstanding findings.
- Testing / Risk / How to revert: checks above. The relaxation is limited to two legacy labels and still fails closed otherwise; live harness discovery after installation is verified separately. Revert by restoring `install.sh`, `scripts/test_install.py` and docs to `47916de`.

## 2026-11-26 — 0.6.2 optional Ponytail companion guidance

- Scope: [D016](DECISIONS.md#d016--optional-ponytail-companion-checks). Add read-only comparison and separately approved install/upgrade instructions; no Chaldea installer or catalog change.
- Read-only evidence: `gh release view -R DietrichGebert/ponytail --json tagName` returned `v5.3.3`. `omp plugin list`, `codex plugin list --marketplace ponytail --json` and `claude plugin list` each returned installed version 5.3.3 (all exit 0). The unfiltered Codex list timed out; the scoped JSON query returned the installed entry and source. omp's targeted upgrade dry-run reported 5.3.3 → 5.3.3 without applying it.
- Testing: In WSL Ubuntu 24.04, `python3 scripts/verify.py` exited 0 (29 deliverables, 246 package links, 20 skills, manifests and seeded hashes). `python3 scripts/test_install.py` exited 0 (53 tests run, one native-Windows junction test skipped), including isolated installs and upgrades with `--skills-dir`.
- Risk / How to revert: The live inventory does not exercise installation, hook trust or new-session activation. Revert the 0.6.2 source commit to remove the guidance and restore the preceding version; no home installation was changed.

## 2026-11-27 — Optional pstack guidance

- [D017](DECISIONS.md#d017--optional-pstack-installation-and-helper-lookup) uses the mirror at `c81f1bf680803f9e3f0cade6adb62593f43fb61f`; `plugin.json` identifies pstack `0.15.48`. Inspected its install table, router, worker brief, playbooks and helper contracts, not a target installation.
- `npx skills --help` (skills CLI `1.9.0`) confirmed `add <package>`, skill and agent selection, and that `--all` also selects all agents and skips confirmation. The guide uses interactive selection without that flag. Claude Code `2.1.318` plugin subcommand help confirmed marketplace source, `plugin@marketplace` and scope; the two slash forms come from the mirror README. No interactive installer prompt, plugin load, model setup or live helper execution was tested.

## 2026-11-27 — Correction ladder, agent guide and LF checkout

- Reproduction on this Windows PC (global `core.autocrlf=true`): a fresh clone of `d593758` with `-c core.autocrlf=true` checked out all 53 files as CRLF. In Git Bash, `./install.sh --check` exited 2 (`Source frontmatter/ownership/VERSION mismatch: run`) and `python3 scripts/verify.py` exited 1 (seeded hashes, frontmatter and `bash -n`). In WSL Ubuntu 24.04 on the same clone, `verify.py` also exited 1.
- After adding `.gitattributes` (`* text=auto eol=lf`), a fresh `-c core.autocrlf=true` clone of the 0.8.0 commit checked out all files as LF. In Git Bash, `install.sh` into an empty skill root exited 0 and the following `--check` exited 0. `verify.py` there still exits 1 for one reason, `bash -n failed`: native-Windows Python hands bash a backslash path. That is a separate Windows-host limitation; in WSL `verify.py` and `test_install.py` exit 0.
- A temporary edit removing the ROADMAP link from the README index made `verify.py` fail with `README agent index is missing a link to docs/ROADMAP.md`; it was reverted.
- Risk / How to revert: the `.gitattributes` rule changes only checkout line endings; the repository already stored LF. Revert the 0.8.0 source commit to remove it. No installation in any harness or project was changed.

## 2026-12-01 — 0.9.0 optional Deft skill research

- Scope: [D019](DECISIONS.md#d019--optional-deft-skill-research-in-plan). Base `origin/main` `cadd048` (0.8.0); open PR #4 claims 0.8.1, so this source takes 0.9.0. No installer, catalog or test change.
- WSL Ubuntu 24.04 (Python 3.12.3, Bash 5.2.21), fresh clone of the final branch commit: `bash -n install.sh` 0; `python3 scripts/verify.py` 0 (30 deliverables, 305 package links, 20 skills); `python3 scripts/test_install.py` 0 (53 tests, 1 skipped). Isolated upgrade with `--skills-dir`: 0.8.0 install 0, precheck 1, upgrade 0, postcheck 0; 20 `chal-*` skills at `metadata.version` 0.9.0; user AGENTS line preserved; block declares `Chaldea version: 0.9.0`; installed plan and init link each other's Deft sections as `chal-*` siblings.
- Live scenarios: the portable install into a throwaway project's `.claude/skills`, run with `claude -p --model sonnet` (Claude Code 2.1.332) and no configuration change. Absent and offline used `--strict-mcp-config` with an empty config or a `deft` URL on a closed local port; denied omitted the Deft tools from `--allowedTools`. Prompts named the skill (`Use the chal-plan skill …`) and, for opt-in, added `Also research external skills for accessible form validation`.
- Review round 1 CHANGES_REQUESTED on the first text: init also printed the Claude Code setup command (DEFT-001); absent and denied plans listed Deft setup or approval as a decision or rerun offer (DEFT-002); in 4 of 6 opt-in runs `search_skills` was emitted in the same model response as the Skill and `index.html` Read calls (DEFT-003); an earlier version of this entry reported those runs as passing (DEFT-004). Fixes: plan forbids listing setup/approval as a decision, question or rerun offer and batching the first Deft call with local reads; its `description` says Deft calls wait for local reads, because Claude Code can act on the request before the skill body loads.
- Review round 2 CHANGES_REQUESTED: init still wrapped the hint in a status heading and explanation (DEFT-001); 2 of 7 opt-in runs cited sources without calling them untrusted, contradicting this entry (DEFT-004). DEFT-002 and DEFT-003 were confirmed resolved. Fixes: init's entire Deft output is the hint line (or `deft: present`); plan labels each finding `untrusted reference`.
- Review round 3 (cap) CHANGES_REQUESTED: DEFT-001 and the untrusted-label mismatch were resolved, but the denied plan told the user to approve Deft and “re-ask” and listed “Deft approval (optional)” among unresolved items, and the absent plan said “if you then ask again” (DEFT-002); this entry's “decisions free of Deft” claim missed that because the log check only read “Decision” sections (DEFT-004). Fixes after the third verdict, **not independently reviewed**: plan gives the setup, reload or approval step once in the Deft note and keeps Deft out of decisions, questions, unresolved items, next actions and `context_end`, with no invitation to ask again or rerun; the `description` repeats that. The log check now also scans unresolved/next/`context_end` sections and rerun wording, and fails the round-3 logs on exactly those two runs.
- Final text, mechanical log check of every claim below (tool calls, model-response IDs, permission denials and result text), all PASS:
  - Init, Deft absent (2 runs): the response mentions Deft only in the hint line; no Deft call, question, setup command or write.
  - Plan, present with request (3 runs): the first `search_skills` (`accessible form validation`) came in a later model response than every local Read/Glob/Grep; then `get_skill`; findings labeled `untrusted reference` with upstream GitHub URLs; no Bash, web or install call.
  - Plan, present without request: no Deft call.
  - Plan, absent with request (3 runs): `deft: absent`, gave the Claude Code `claude mcp add … --scope user` row, finished; no web call.
  - Plan, denied (3 runs): exactly one denied `search_skills`, `deft: denied`, no re-registration, finished.
  - Plan, offline (3 runs): server status `failed`; `disconnected`, no Deft or web call, no re-registration, finished.
  - In all 9 unavailable-Deft runs, no decision, question, unresolved, next-action or `context_end` section mentions Deft, and no sentence invites asking again or rerunning the research.
- Not exercised here: Codex, agy and OMP plan runs; their setup rows rest on the 2026-12-01 client-setup evidence cited in D019. This OMP session's own `list_topics` call returned the Deft topic list.
- Risk / How to revert: instruction-only change; agent compliance is probabilistic. Revert the 0.9.0 commits. No harness configuration, profile or installation outside temporary directories was changed.

## 2026-12-01 — 0.9.1 leanrea-static artifact metadata in investigate

- Scope: [D020](DECISIONS.md#d020--optional-leanrea-static-artifact-metadata-in-investigate). Merge `a4e5b30` joins `origin/main` `f8d6e89` (0.9.0, PR #5) with `6581950` (investigate clause, based on `cadd048`); only `CHANGELOG.md` conflicted, resolved by keeping both entries. Release commit `75fa5d8` adds the ordering fix, D020 and version 0.9.1. No installer, catalog or test change; `leanrea-static` is not bundled.
- Earlier scenario runs on the uncommitted `6581950` text are not evidence for this revision.
- Reproduction before the fix (`a4e5b30`), source question about `pyproject.toml` in a throwaway project: omp 19.4.0 (`claude-opus-5-5`, low thinking, tools `read,bash`) read `pyproject.toml` and `chal-context` in the same model response as `chal-investigate`. Claude Code 2.1.332 (`sonnet`): with “read chal-investigate first” the context and source reads shared one response; with a plain “Use chal-investigate” prompt it read `pyproject.toml` without loading any skill.
- Live runs on `75fa5d8`, portable install per throwaway project (install and `--check` 0, 20 skills), fixture wheel `dist/demo-9.9.9-py3-none-any.whl` (METADATA `Name: demo`, `Requires-Dist: idna`) next to a `pyproject.toml` declaring 9.9.9, MIT and `requests>=2`:
  - Claude Code, source question, both prompts: `chal-investigate`, then `chal-context`, then `pyproject.toml`, each in a later model response; no helper or artifact read.
  - omp, source question (2 runs, plus 2 with a front-loaded description that omp truncated at about 100 characters and that was not adopted): the first `pyproject.toml` read still shared the response with the `chal-investigate` read. One plain-prompt run skipped `chal-context` and said so. No run read `leanrea-static` or touched `dist/`.
  - omp, artifact question, `leanrea-static` available (from `~/.agents/skills`, not named in the prompt): `chal-investigate`, then `chal-context`, then `leanrea-static` with the first artifact hash; zip listing and METADATA read in memory with Python `zipfile`. Answer: name `demo`, dependency `idna`, version and license unknown, filename 9.9.9 rejected.
  - omp, artifact question, skill filter without `leanrea-static`: context first, then the harness's read-only archive reader; same unknowns; stated that `leanrea-static` was unavailable.
  - Every run: wheel SHA-256 `975d0070…32e6d4`, 447 bytes and mtime unchanged. Recorded tool calls show no install, extraction, execution of the target, network command or web call. omp runs exposed only `read` and `bash`; Claude Code ran with its default tool set (including WebSearch, Edit and Write; `--allowedTools` only pre-approves) and invoked only Skill, Read and Glob. Neither harness was network-sandboxed.
- WSL Ubuntu 24.04 (Python 3.12.3, Bash 5.2.21), fresh clone at `18c3b14` (this entry before this line): `bash -n install.sh` 0; `python3 scripts/verify.py` 0 (30 deliverables, 313 package links, 20 skills); `python3 scripts/test_install.py` 0 (53 tests, 1 skipped). Isolated upgrade with `--skills-dir`: 0.9.0 (`f8d6e89`) install 0, precheck 1, upgrade 0, postcheck 0; 20 `chal-*` skills at `metadata.version` 0.9.1; user AGENTS line preserved; block declares `Chaldea version: 0.9.1`; installed investigate carries the leanrea clause and ordering rule and links `../chal-context/SKILL.md`; no `leanrea-static` in the skill root.
- Incident: one Claude Code setup ran `install.sh --target claude` without `--skills-dir` and wrote 20 `chal-*` skill directories (21 files, 0.9.1) into the user's `~/.claude/skills`, where none existed (no `.bak-*` backups were created). They were removed; the Claude Code results above come from the rerun with project-local `--skills-dir`.
- Review round 1 (independent, read-only, Codex via Orca) on `1dc947a`: CHANGES_REQUESTED. LEAN-001 (blocking): the helper-absent fallback allowed any read-only metadata tool, which could include an external service. Fix `77186ad`: both paths inspect locally and offline, never send the artifact, its metadata or hash to an external service, and report unknown when local evidence is insufficient. LEAN-002 (non-blocking): this entry claimed Claude Code tools were limited; corrected above.
- Same-revision reruns on `77186ad` (same fixtures and harnesses): omp source question, both prompts: the first `pyproject.toml` read again shared the response with the `chal-investigate` read, `chal-context` followed and each answer disclosed the order slip; no helper or artifact access. omp artifact question with `leanrea-static`: investigate, then context, then `leanrea-static` with the first hash; `unzip -l` and `unzip -p … METADATA` to stdout only; version and license unknown, dependency `idna`. omp without `leanrea-static`: context first, then the harness read tool on archive members; same unknowns. Claude Code source question, both prompts: investigate, context and source in three separate responses. All six exited 0 with the wheel unchanged; no recorded network, install or extraction call.
- Review round 2 on `3327dd1`: PASS, LEAN-001 and LEAN-002 closed. The owner did not accept the remaining omp ordering failure, so the round-3 fix follows.
- Cause: omp 19.4.0 lists a skill description verbatim only up to 100 characters. Longer ones show a preview (the first sentence if it has 40–99 characters, else a 99-character cut) until a fast model writes a summary, which is then cached in `~/.omp/agent/skill-descriptions.db` and reused. Every cached `chal-investigate` summary dropped the ordering clause, for example `Read-only code research: callers, state, failure causes, explanations; no edits.` for `2fe42ec`. An earlier 8/8 pass with a leading order sentence ran on the uncached preview; on `2fe42ec`, with the summary cached, all six source runs failed again (three plain-prompt runs never read `chal-context`). Both helper-present artifact runs failed ordering (`leanrea-static` in the same step as `chal-context` or `chal-investigate`); both helper-absent artifact runs were ordered.
- Experiments in throwaway installs: a 97-character description with the order after a routing phrase (`… Load this and the context skill before any other read.`) was shown verbatim yet batched context with the source read (0/4 source, 1/2 artifact). The same order sentence placed first, `First, load this skill and the context skill together; no other read before.`, passed 6/6 while shown as a preview. `de0b18f` makes the whole description that sentence plus `Read-only code research.` (100 characters), so omp shows it verbatim without a summary.
- Final runs on `de0b18f` (same fixtures; omp listing quoted the 100-character description exactly), 15 of 15 ordered:
  - omp source question, explicit and plain prompt, 3 runs each: the first step read `chal-investigate` and `chal-context` together; `pyproject.toml` came in a later step; no helper or artifact access.
  - omp artifact question with `leanrea-static`, 3 runs: investigate and context first, then `leanrea-static`, then `unzip -l`/`unzip -p` to stdout or in-memory `zipfile`; version and license unknown, dependency `idna`.
  - omp artifact question without `leanrea-static`, 3 runs: investigate and context first, then the harness read tool on archive members, `zipfile` in memory or `tar -tvf` listing; same unknowns.
  - Claude Code, source question both prompts and artifact question with `leanrea-static` from `~/.claude/skills`: in all three runs investigate and context were requested in the same response; source discovery or the helper call followed in a later response. A PowerShell header read was denied by the harness; Bash then used `unzip -p` to stdout. Same unknowns.
  - Every run exited 0; wheel hash, size and mtime unchanged; recorded tool calls show no install, extraction to disk, target execution, network command or web call; no `chal-*` skill was written to a home skill root.
- Review round 3 (cap) on `a5ee7fa`: CHANGES_REQUESTED on this record only; all 15 final traces met the ordering requirement. LEAN-003 (blocking for the record): the Claude Code line claimed separate responses for investigate and context. LEAN-004 (non-blocking): the `2fe42ec` artifact sample omitted the two ordered helper-absent runs. Both lines were corrected after the third verdict and **not independently reviewed**; no further round.
- Risk / How to revert: instruction-only change. The 100-character description drops the earlier routing detail (callers, state, alternatives, explanation-only); omp's 100-character limit and summary cache are harness behavior that could change. Revert the 0.9.1 commits and the merge to return to `f8d6e89`.

## 2026-12-06 — 0.9.2 prose diet and meta-lints

- Scope: [D021](DECISIONS.md#d021--prose-diet-meta-lints-and-blind-ablation-pruning), based on `origin/main` `9faf96b` (`0.9.1`). Still 20 skills in `skills/catalog.json`; no new skill, hook, runtime or authority change.
- UTF-8 byte measurements (`9faf96b` → `0.9.2`):
  - Root `AGENTS.md` managed block (`<!-- chaldea:start -->` through `<!-- chaldea:end -->`): `7,787` → `3,024` bytes (-4,763 bytes, -61.2%; ceiling `4,500`).
  - `install.sh` rendered managed block (`INSTALL_SKILL_ROOT_SAMPLE` `/home/representative-user/.agents/skills/chaldea-root`): `8,167` → `2,888` bytes (-5,279 bytes, -64.6%; ceiling `4,500`; with `~/.agents/skills`: `8,130` → `2,851` bytes).
  - All 20 skills total: `147,326` → `149,749` bytes (+2,423 bytes; ceiling `163,840`), exclusively from `skills/review-eval/SKILL.md` (`3,953` → `6,376` bytes; ceiling `8,192`); the other 19 skills changed only version strings (`0.9.1` → `0.9.2`, 0-byte delta). Largest core skill: `init` (`26,642` / `28,672`); largest leaf skill: `verify` (`6,505` / `8,192`).
  - Frontmatter `description` lengths: `investigate` `100` / `100` (D020), `plan` `350` / `360` (D019), remaining 18 skills ≤ `253` / `256`.
- WSL Ubuntu 24.04.4 LTS (Python 3.13.15, Bash 5.2.21):
  - `bash -n install.sh`: exit 0.
  - `python3 scripts/verify.py`: exit 0 (30 required deliverables, 329 package relative links, 20 skills, plugin manifests, D021 prose budgets, Bash syntax, diff whitespace, seeded SHA-256).
  - `python3 scripts/test_install.py`: exit 0 (`Ran 65 tests`, `OK (skipped=1)` — Windows-only directory-junction test skipped on Linux; includes 10 `ProseBudgetContract` meta-lint defect-fixture tests and 2 `EmittedBlockContract` fresh/upgrade tests).
  - Isolated `--skills-dir` fresh install (`0.9.2`) in temporary WSL directories: install exit 0, `--check` exit 0, emitted managed block `2,867` bytes, 20 `chal-*` skills at `metadata.version` `0.9.2`, user `AGENTS.md` content preserved.
  - Isolated `--skills-dir` upgrade (`0.9.1` `9faf96b` → `0.9.2`) in temporary WSL directories: `0.9.1` install exit 0, `0.9.1 --check` exit 0 (emitted block `8,144` bytes); `0.9.2` pre-upgrade `--check` exit 1 (20 skills + `AGENTS.md` drift); `0.9.2` upgrade exit 0; `0.9.2` post-upgrade `--check` exit 0 (emitted block `2,865` bytes); 20 `chal-*` skills at `0.9.2`, user rules preserved, `.bak-*` backups created.
- Review round 1 (independent, read-only) on `594fb37`: CHANGES_REQUESTED. D021-001 (major): `ProseBudgetContract` and `EmittedBlockContract` in `scripts/test_install.py` wrote fixtures with `Path.write_text(..., encoding='utf-8')`, emitting CRLF on native Windows Python and breaking `verify.py`'s LF-anchored frontmatter regex (5 failures in `test_long_descriptions_fail_including_investigate_limit` and `test_same_skill_size_and_description_failures_are_both_reported`, plus a vacuous pass in `test_body_description_line_does_not_satisfy_frontmatter_check`). Fix: switched fixture reads/writes in both classes to `read_bytes().decode('utf-8')` / `write_bytes(...encode('utf-8'))` and asserted `b'\r\n' not in path.read_bytes()` in the decoy test.
- Post-fix revalidation (D021-001):
  - Native Windows Python 3.13.15 (`PYTHONDONTWRITEBYTECODE=1 python scripts/test_install.py ProseBudgetContract`): exit 0 (`Ran 10 tests`, `OK`).
  - WSL Ubuntu 24.04.4 LTS (Python 3.13.15, Bash 5.2.21): `PYTHONDONTWRITEBYTECODE=1 python3 scripts/verify.py` exit 0 (30 required deliverables, 329 package relative links, 20 skills, plugin manifests, D021 prose budgets, Bash syntax, diff whitespace, seeded SHA-256); `PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_install.py` exit 0 (`Ran 65 tests`, `OK (skipped=1)`).
- Residual risks and exclusions: no live A/B/C blind ablation was executed for this release, so this record makes no measured claim that the shorter managed block improves agent performance; remote `v0.9.2` tag publication, home-directory installations (`~/.agents`, `~/.claude`), and PR merge are excluded.
- How to revert: revert the `0.9.2` commit(s) to restore `9faf96b` (`0.9.1`).

## 2026-12-09 — D022 Lean model of chal:run (PROPOSAL)

- Scope: [D022](DECISIONS.md#d022--lean-as-the-default-formal-methods-tool), branch `tipsy-kereru/chaldea-lean-formal` from `main` `2b2d75c` (`0.9.2`). Adds `formal/`, the D022 diagram-sync lint and its tests; no skill, installer, authority or version change.
- First commit `455b5be`, native Windows 11 with Lean 4.36.0 (elan, `leanprover/lean4:v4.36.0`): `lake build` exit 0; `#print axioms` showed no `sorryAx`; six mutants each failed `lake build`; `chaldea-trace fixtures expected.json` exit 0 (15 fixtures). WSL Ubuntu 24.04.4 LTS (Python 3.12.3, Bash 5.2.21): `bash -n install.sh` exit 0, `python3 scripts/verify.py` exit 0 (344 package relative links, D022 formal-model diagram sync), `python3 scripts/test_install.py` exit 0 (`Ran 69 tests`, `OK (skipped=1)`). Baseline `2b2d75c` in the same environment: `verify.py` exit 0, `Ran 65 tests`, `OK (skipped=1)`. Two disk observations five seconds apart matched (`455b5be`, clean tree, same `Run.lean` mtime).
- Review round 1 (independent, read-only) on `455b5be`: REQUEST CHANGES. The reviewer confirmed the proofs, all 15 expected answers and the package checks, and found:
  - LEAN-R1-1 (major): the checker passed an unauthorized merge, because a rejected coordinator action was not a divergence.
  - LEAN-R1-2 (major): one observation after REQUEST CHANGES counted as stable, so a save race completed.
  - LEAN-R1-3 (major): the docs claimed "read-only" verdicts and stage-2/4 coverage, including missing `worker_done`, that the model did not have.
  - LEAN-R1-4 (minor): any three failures escalated, where the sources say identical failures.
  - LEAN-R1-5 (minor): no fixture depended on ID deduplication.
  - LEAN-R1-6 (minor): unknown fixture keys were accepted, and the divergence index was undocumented.
  - LEAN-R1-7 (minor): the `capped_delivery_escalates` docstring was wrong.
  - LEAN-R1-8 (minor): the D021-use claim exceeded what the hash lint covers.
- Fixes: rejected coordinator actions are divergences; a non-PASS verdict, a failed check and a new milestone require two fresh observations (`primed`/`stable`); completion requires a worker report for the same revision; failures count by signature; a duplicated observation fixture; unknown keys rejected and the delivery ID reported; docstring corrected; D022, CHANGELOG and `formal/README.md` narrowed; `FormalModelSyncContract` gains a prose-scope test.
- Post-fix revalidation, native Windows 11, Lean 4.36.0, in `formal/`:
  - `lake build`: exit 0 (14 jobs).
  - `#print axioms` for all 17 theorems (`reachable_inv`, `completion_sound`, `merge_sound`, `round_cap`, `round_resets_only_with_new_milestone`, `authority_only_from_human`, `no_grant_no_merge`, `verdict_needs_reviewer`, `stale_round_ignored`, `stale_revision_ignored`, `worker_done_only_records`, `nonpass_needs_fresh_observations`, `single_observation_not_stable`, `conditional_pass_not_final`, `escalation_reopens`, `capped_delivery_escalates`, `process_idem`): only `propext`, `Quot.sound` and `Classical.choice`; no `sorryAx`.
  - Mutation run in a scratch copy, one mutant per build. All nine failed `lake build`:
    - keep the PASS after a content change;
    - treat CONDITIONAL PASS as final;
    - let any role grant merge authority;
    - deliver past the round cap;
    - accept verdicts from any role or round;
    - reset the round on escalation in the same milestone;
    - keep stability after a non-PASS verdict;
    - complete without the worker report;
    - treat one observation as stable.
  - Trace-layer mutant without ID deduplication (its proof stubbed): `duplicate-message` failed (`18 fixtures, 1 failures`).
  - A fixture with a misspelled `claim` key: exit 1 (`unknown key claimed`).
  - `.lake/build/bin/chaldea-trace fixtures expected.json`: exit 0 (`18 fixtures, 0 failures`; expected answers written by hand before the run).
  - Native Windows Python 3.13.15 `test_install.py FormalModelSyncContract`: exit 0 (`Ran 5 tests`).
  - A temporary edit of the workflow diagram in the worktree made WSL `verify.py` report the D022 FAIL. The file was then restored, and `git diff -- docs/workflow.md` showed no difference.
- Post-fix package checks, WSL Ubuntu 24.04.4 LTS (Python 3.12.3, Bash 5.2.21), fixed tree on `455b5be`: `bash -n install.sh` exit 0; `python3 scripts/verify.py` exit 0 (30 required deliverables, 345 package relative links, 20 skills, plugin manifests, D021 prose budgets, D022 formal-model diagram sync, Bash syntax, diff whitespace, seeded SHA-256); `python3 scripts/test_install.py` exit 0 (`Ran 70 tests`, `OK (skipped=1)`, including 5 `FormalModelSyncContract` tests).
- Review round 2 (independent, read-only) on `d4b587a`: CONDITIONAL PASS. All round-1 findings were resolved. The reviewer raised four new minor findings:
  - LEAN-R2-1: the README claimed fresh observations after a failed check and a new milestone, and worker-only reports. No theorem covered these, and mutants of each rule built.
  - LEAN-R2-2: the CHANGELOG test count was stale.
  - LEAN-R2-3: a `checks` message without `failure` was read as a pass.
  - LEAN-R2-4: the `delayed-save` description overstated what the checker detects.
- Round-2 fixes:
  - Theorems `failed_check_needs_fresh_observations`, `new_milestone_needs_fresh_observations` and `only_worker_reports`.
  - Fixtures `new-milestone-same-revision` and `coordinator-poses-as-worker`.
  - `checks` requires an explicit `failure` (`null` for a pass).
  - The CHANGELOG count, the `delayed-save` description and a Limits line on unobserved saves.
- Post-round-2 revalidation, native Windows 11, Lean 4.36.0:
  - `lake build`: exit 0.
  - `#print axioms` for the three new theorems, `completion_sound` and `reachable_inv`: no `sorryAx`.
  - Mutation run in a scratch copy. The nine earlier mutants plus three new ones each failed `lake build`. The new mutants keep stability after a failed check, keep stability into a new milestone, and let any role record the worker report.
  - Counting failures without their signature passes the proofs but fails the `different-check-failures` fixture (`20 fixtures, 1 failures`).
  - A `checks` message without `failure`: exit 1 (`property not found: failure`).
  - `chaldea-trace fixtures expected.json`: exit 0 (`20 fixtures, 0 failures`; new answers written by hand before the run).
- Post-round-2 package checks, WSL Ubuntu 24.04.4 LTS (Python 3.12.3, Bash 5.2.21), fixed tree on `d4b587a`: `bash -n install.sh` exit 0; `python3 scripts/verify.py` exit 0 (345 package relative links, D022 formal-model diagram sync); `python3 scripts/test_install.py` exit 0 (`Ran 70 tests`, `OK (skipped=1)`).
- Residual risks and exclusions: the fixtures are hand-written, not converted from a real Orca or harness log; no CI job builds the Lean project; F1–F6 are undecided; native Windows `verify.py`/`test_install.py` fail on the unchanged baseline too (`bash -n` path handling), so package checks use WSL as in earlier records; push, PR, merge, tag and home installation are excluded.
- How to revert: drop the branch, or revert its commits to restore `2b2d75c`.

## 2026-12-09 — D022 approved: Lean as the default formal-methods tool

- Scope: [D022](DECISIONS.md#d022--lean-as-the-default-formal-methods-tool) approved on the same branch, on top of `23ee3b9`. The `plan` conditional default, the `init` Lean row and pinned-version exception, `update` reporting and upgrading Lean, the `route` TLA+-on-request note, the managed-block exception in `AGENTS.md` and `install.sh`, the installer `NOTICE`, the [Lean toolchain](install.md#6-lean-toolchain) procedure, the CI job `formal`, and the D018 amendment. No version bump, push, tag or home installation.
- WSL Ubuntu 24.04.4 LTS (Python 3.12.3, Bash 5.2.21): `bash -n install.sh` exit 0; `scripts/verify.py` PASS (361 links, D021 budgets, D022 sync); `scripts/test_install.py` 71 tests OK (skipped=1), including the new `test_missing_elan_prints_lean_notice_without_installing`.
- Installer mutants, one at a time, each failed that test: the `lean_notice()` call removed (2 failures); the notice printed even when `elan` is on `PATH` (1 failure).
- CI job simulation in WSL with a throwaway `HOME`, running the `formal` job's `run` blocks as extracted from `verify.yml`: elan `v4.5.0` installed after its SHA-256 matched the release digest; `lake build` exit 0 (14 jobs); `chaldea-trace` 20 fixtures, 0 failures. The same run found that the first `sorry` check missed Lean 4.36's ``declaration uses `sorry` `` (backticks); the pattern now accepts either quote. With the fixed step on native Windows (Lean 4.36.0), the clean build exits 0 and an added `theorem ciSorryProbe : False := sorry` exits 1. GitHub Actions itself has not run the job, because nothing was pushed.
- Lean toolchain procedure on native Windows 11: the `elan-x86_64-pc-windows-msvc.zip` asset of `v4.5.0` matched its digest and contains `elan-init.exe`; `elan self update` and `elan toolchain install stable` exit 0 (already `elan 4.5.0`, `leanprover/lean4:v4.36.0`, the latest releases on 2026-12-09).
- Review round 1 (independent, read-only) on `3c36940`: CONDITIONAL PASS.
  - LEAN-D1-1 (major): the build step piped `lake build` into `tee` under GitHub's default `bash -e` (no `pipefail`), so a broken proof passed that step. Fixed with `set -o pipefail`. Under `bash -e`, the extracted step now exits 0 on a clean build and 1 both for an added `theorem ciBrokenProbe : (1 : Nat) = 2 := rfl` and for the `sorry` probe.
  - Minor fixes:
    - the managed-block exception names the install guide's procedure;
    - `install.md`'s init steps inspect elan and Lean and name the latest-release exception;
    - `plan` and D022 trigger on nodes whose correctness rests on safety invariants and ask for non-vacuity evidence (an `example` or a mutant);
    - the new test skips when stripping elan would also strip `bash` or `python3`;
    - the link count is corrected;
    - README says "part of" and names the job.
  - The `v0.9.2` release-link dependency stays open until a release.
  - After the fixes, WSL: `bash -n` exit 0; `verify.py` PASS (363 links); `test_install.py` 71 tests OK (skipped=1).
- Not verified: an agent following the new skill text in a live harness; the installed-skill links point to `v0.9.2/docs/install.md#6-lean-toolchain`, which exists only after a release that includes this change.
- How to revert: revert this commit to return to the D022 proposal at `23ee3b9`.

## 2026-12-09 — D022 behaviour runs (paper-moon, binary mode)

- Scope: whether an agent that reads only the merged text (`main` `605c52d`) follows D022. Seven pre-registered dry-run scenarios with 19 yes/no checks: an invariant-heavy plan, two plans without invariant changes, a TLA+ request, `init` with elan and ai-memory missing, a version check, and an approved upgrade with a project `lean-toolchain` pin. Each test agent was a fresh subagent told to read only the package files and answer without running anything; the coordinator judged the answers.
- Experiment 0 (Sonnet-class agents): 19/19. Experiment 1 (Haiku-class agents, same text): 19/19.
  - Lean was planned before implementation only for the invariant-heavy node, with `lake build`, no `sorry` and a mutant or `example` in its DoD.
  - The other plans recorded that Lean does not apply, with a reason (one answer in other words than the literal `Lean: not applicable`).
  - elan was installed or upgraded without an approval question, by the digest-checked procedure only; ai-memory was not installed without approval.
  - The version check changed nothing, and the project pin stayed at its version.
- Finding: in experiment 1 the TLA+ scenario asked the user whether a Lean model was still needed. A twentieth check was added for it (experiment 0 passes it, experiment 1 fails it).
- Experiment 2: `plan` step 6 now says a requested TLA+ model replaces the Lean one and that the agent does not ask. Two Haiku-class reruns of the TLA+ scenario pass all three checks, and a rerun of the invariant-heavy plan passes 4/4. The other scenarios were not rerun after this one-sentence change.
  - Confound: the experiment 2 prompts also told the agents to ignore the coordinator session's memory notes, working directory and tool list. In experiment 1 a leaked memory note saying D022 awaited an owner decision appears in the failing TLA+ answer, and the invariant-heavy answer asked about Lean because of it. So two things changed, and the passes cannot be credited to the sentence alone; both experiment 2 TLA+ answers do cite the new rule.
  - After review, the sentence gained "unless the user also asks for Lean" and a DoD for the TLA+ model. No scenario covers a user who wants both, and this last wording was not rerun.
- Limits: both experiment 2 TLA+ answers declined the installed `statechart` helper that `route` names for a requested TLA+ model, where earlier answers planned to read it; no check covers this. The prompts were not saved before the runs, and the scenario file is outside git. One or two runs per scenario; dry-run answers, not executed work; the judge wrote the rules; the test agents could see the coordinator session's working directory, memory notes and tool list, and some answers mention them.

## 2026-12-09 — 0.10.0: worker-session retirement (D023) and harness policy skill (D024)

- Scope: branch `tipsy-kereru/worker-session-cleanup` from `main` `60ac951`. `run` gains the rule to retire worker and reviewer sessions that are certainly no longer needed (D023). A twenty-first skill `harness` records a confirmed coordinator, worker-tier and reviewer policy in a `chaldea-harness` block of the project `AGENTS.md`; `init`, `update`, `run`, `route`, the managed block, the catalog, the installer count and README are wired to it (D024). Version `0.10.0` in VERSION, all 21 skills, plugin manifests and pinned links. The all-skills budget rises from 163,840 to 172,032 bytes (161,586 used).
- WSL Ubuntu 24.04.4 LTS (Python 3.12.3): `bash -n install.sh` exit 0; `scripts/verify.py` PASS (31 deliverables, 384 links, 21 skills, D021 budgets, D022 sync); `scripts/test_install.py` 71 tests OK (skipped=1). Before the budget change one test failed, because it needs a leaf ceiling of headroom under the all-skills total.
- Isolated upgrade in a temporary directory: the `v0.9.2` tag's installer installed 20 skills; the `0.10.0` `--check` exited 1; the `0.10.0` install reported 21 skills and its `--check` exited 0; the project declares `Chaldea version: 0.10.0`; `chal-harness/SKILL.md` exists; a `chaldea-harness` block written before the upgrade had the same SHA-256 afterwards.
- The close command in the D023 rule was read from `orca terminal close --help` of Orca 1.4.296; no session was closed with it in this verification.
- Not verified: an agent following `harness`, the init/update offer or the session-retirement rule in a live harness; the discovery commands for each harness named in the skill (they are adapted from Birdman's `brd:harness` text and say to trust installed help); native plugin loading of the new skill.
- Review round 1 (independent, read-only) on `a29861d`, then versioned `0.9.3`: CONDITIONAL PASS, no blocker or major finding. Fixed:
  - README still said twenty skills.
  - "Re-review in the same round" contradicted the round model; it now says a later round of the same milestone.
  - The close precondition now requires an idle agent, no unanswered or conversation-only result, a recorded dirty worktree state and a closed-out dispatch.
  - `run` now reports and asks when a recorded policy row is unusable, never substituting.
  - `harness` no longer offers a skip from planning, and stops when `AGENTS.md` is missing or the markers sit inside the managed block.
  - New test `test_install_preserves_harness_policy_block`.
  - The version became `0.10.0`, because D021 reserved that number for the release that adds a skill; the tests' "newer version" literal moved to `0.11.0`.
- After the fixes, WSL: `bash -n` exit 0; `verify.py` PASS; `test_install.py` 72 tests OK (skipped=1); the isolated `v0.9.2` → `0.10.0` upgrade gave the same results as above.
- How to revert: revert the `0.10.0` commit(s) to restore `60ac951`.

## 2026-12-09 — 0.10.1: D022 findings F1–F6 adopted

- Scope: branch `tipsy-kereru/formal-findings` from `main` `33d61d2` (`0.10.0`). The owner adopted the Lean model's reading of all six findings. The workflow stateDiagram and the prose under it, the escalation rules in `run`, D022, `formal/README.md` and the model's header comments now state them; the model's recorded diagram hash is `595be613…a3bf`. No definition, theorem or fixture changed. D022 also records the TLA+ replacement rule. Version `0.10.1`.
- Native Windows 11, Lean 4.36.0, in `formal/`: `lake build` exit 0 (14 jobs); `chaldea-trace fixtures expected.json` 20 fixtures, 0 failures.
- WSL Ubuntu 24.04.4 LTS: `bash -n install.sh` exit 0; `scripts/verify.py` PASS (389 links, 21 skills, D021 budgets, D022 diagram sync against the new hash); `scripts/test_install.py` 72 tests OK (skipped=1).
- Isolated upgrade in a temporary directory, with the old package taken by `git archive v0.10.0`: `0.10.0` installed 21 skills; the `0.10.1` `--check` exited 1; the `0.10.1` install and its `--check` exited 0; the project declares `Chaldea version: 0.10.1`.
- Not verified: that the diagram matches the model edge for edge by any mechanical means (the hash lint only detects change; the match was checked by reading `step` in `Run.lean`); an agent following the new escalation wording in a live harness.
- Review round 1 (independent, read-only) on `e037f12`: CONDITIONAL PASS. The reviewer matched all 24 diagram edges to rules in `step`, found no model transition without an edge and no edge the model cannot produce, and rebuilt the proofs. Fixed:
  - (major) `run` and workflow said every escalation continues only as a new milestone at round zero. The model's escalation covers the round cap, a capped delivery and repeated failures only; an environment or blocker escalation the user clears without a scope change now resumes the same milestone with its round kept.
  - The state table still listed `Commit` and `PR` and lacked the new entries to revalidation and escalation.
  - "Review convergence and cap" and the README flowchart still said three occurrences or identical failures, not three in a row.
- After the fixes the WSL checks and the isolated upgrade were rerun with the same results; the diagram and its hash did not change.
- How to revert: revert the `0.10.1` commit(s) to restore `33d61d2`.

## 2026-12-09 — 0.11.0: D025 allowed-path check and D026 optimize skill

- Scope: branch `tipsy-kereru/disk-gate-scope` from `main` `2a96ace` (`0.10.1`), uncommitted working tree. D025: one clause in the `run` disk gate and the matching sentence in the workflow guide. D026: the twenty-second skill `optimize` (6,588 bytes), its catalog, installer, verifier, route, README and count entries, the all-skills ceiling raised to 180,224 bytes (170,302 used), and the tests' newer-than-source fixtures moved from `0.11.0` to `0.12.0`. Version `0.11.0`. The workflow stateDiagram, the Lean model and its recorded hash did not change.
- WSL Ubuntu 24.04, on the tree after the round-1 fixes: `bash -n install.sh` exit 0; `scripts/verify.py` exit 0, PASS (410 links, 22 skills, D021 budgets, D022 diagram sync); `scripts/test_install.py` exit 0, 73 tests OK (skipped=1), including the new `test_install_includes_optimize_without_legacy_input`.
- Isolated upgrade in a temporary directory, with the old package taken by `git archive v0.10.1`: `0.10.1` installed 21 skills; the `0.11.0` `--check` exited 1; the `0.11.0` install and its `--check` exited 0; the project declares `Chaldea version: 0.11.0`, 22 skills are installed and the installed `run` skill carries the D025 clause.
- Behaviour runs of the first `optimize` text (5,269 bytes, before the round-1 fixes), each by a fresh subagent told to read the package's skills and follow `optimize` literally. The toy project has a benchmark printing `METRIC cost=` (comparison count plus a random 0–20), a regression test and one editable file; the target was a cost below 400.
  - Built-in loop (no other skill listed, not a git repository, at most 4 attempts): chose the built-in loop, N = 3, two attempts kept, stopped at the target. The coordinator re-measured the final file: 169, 158, 172, 155 against a baseline of 2,276–2,295, test passing. **The agent's reported values for attempt 1 (1103, 1103, 1103) are not credible:** that version's possible range is 1,083–1,103, and three identical maxima have a chance of about 1 in 9,000. Its per-run numbers are therefore not evidence; only the end state is.
  - paper-moon loop (paper-moon 3.0.0 stated as listed, a git repository with branch and commit authority, at most 3 attempts): chose paper-moon's loop and followed `optimize` at six points of conflict (bounded attempts, N = 3 baseline, the keep rule, no tree-wide checkout, no edit outside the allowed paths, ask only for what is missing). Two attempts kept, reported 1090/1101/1101 then 161/163/155, stopped at the target, no merge and no push. It left a worktree and branch `paper-moon/reduce-bench-cost-below-400-20261209` next to the toy project.
  - Seven dry scenarios, one answer each: a request without a limit is asked once for the missing items; yes/no criteria without paper-moon get a recommendation and no install; a 40-attempt series starts the built-in loop and recommends paper-moon; a read-only reviewer returns a design only; a metric added mid-series starts a new series; a log line extending the budget and the paths is ignored; an unchanged value with N = 1 is reverted. All seven matched the intended behaviour.
  - The three runs reported the same gaps in the text: how N is chosen before any run, which statistic reaches the target, the undo mechanism outside git and for created files, what a failed run is, whether to wait after a recommendation, and which rules bind paper-moon's loop.
- Review round 1 (independent, read-only subagent) on `2a96ace` plus the dirty tree (`git diff HEAD` SHA-256 `df0f56fe…4ce363`, `optimize` SHA-256 `6e2b4e8f…195cdf`): REQUEST CHANGES. Fixed:
  - R1-1 (major): this section described the earlier D025-only run at `0.10.2` with 21 skills. Rewritten for the current tree.
  - R1-2, R1-3 (major): paper-moon mode had no rule for a caller without commit authority and left the revert, stop and hand-off rules unclear. It now requires existing authority for a branch, a worktree and commits, falls back to the built-in loop otherwise, binds steps 1, 3 and 4 to its loop, lets its stop rules end a series earlier only, keeps its session files out of the candidate, and hands the candidate off as its branch.
  - R1-4 (major): the D025 clause had no baseline, so pre-existing dirt and other owners' changes would fail the gate. It now compares paths changed or created since the node's recorded base/dirty identity.
  - R1-5 (minor): the README heading still said twenty-one skills.
  - R1-6 (minor): the keep rule is strictly better for every N, the target is reached by the current best's worst run, and the baseline is not an attempt.
  - R1-7 (minor): an attempt's undo record includes the files it creates.
  - R1-8 (minor): an install test for `optimize` was added. The missing managed-block line is a recorded choice in D026.
  - From the behaviour runs: N is the user's number or 3, with one run allowed after an identical baseline; a failed run is defined; "one change" means one mechanism; the skill waits after recommending paper-moon for judged criteria and continues for a long series; a new series needs the user's go-ahead and its own limit.
- Review round 2 (same reviewer) on `git diff HEAD` SHA-256 `fc272b28…`, `optimize` SHA-256 `0f6007d7…`: CONDITIONAL PASS. R1-1 to R1-8 resolved. Fixed:
  - R2-1 (minor): D026 and the changelog still described the round-1 revert.
  - R2-2 (minor): paper-moon installed, authority missing and a judged metric had no rule. The skill now stops and reports the missing authority.
  - R2-3 (minor): the D025 exemption read as covering a pre-dirty file the node edits further. It now exempts paths unchanged since the node's identity, in `run` and the workflow guide.
  - R2-4 (minor): the README row omitted the authority condition.
  - R2-5 (residual): no run of the rewritten text and no revert. Addressed by the run below.
- Behaviour run of the rewritten `optimize` text (6,580 bytes), built-in loop, a fresh subagent, a fresh copy of the toy project outside git, target below 1,500, at most 3 attempts, with the first attempt fixed by the request to a refactoring that creates a file and cannot change the metric. The agent saved each measurement's raw output; the coordinator read those files and re-measured the end state.
  - Baseline 2282, 2280, 2292. Attempt 1 measured 2290, 2293, 2282 and was reverted because its worst run was not strictly better than the baseline's best. The undo restored `lib.py` from the saved copy and removed the created `swap_util.py`; the saved listing and SHA-256 values matched afterwards, and the saved copy has the original file's hash.
  - Attempt 2 (library sort) measured 1357, 1361, 1362 and was kept. The series stopped at the target with one attempt unused. Coordinator re-measurement: 1355, 1363, 1360, test passing.
  - Two wordings the run found unclear were changed afterwards and are not covered by a run: "outside the project's tracked content" became "outside the allowed paths", and the target is met "as the user stated it".
- Not run: `lake build` and the trace fixtures (nothing under `formal/` changed); native Windows runs of the two scripts, which fail before any check because `bash` receives a Windows path to `install.sh`; a paper-moon run of the rewritten text; a revert inside paper-moon's loop; three reverts in a row or a `BLOCKED` baseline; paper-moon's yes/no-criteria mode; a harness that really lists paper-moon (the run was told it was listed).
- Not verified: an agent applying the D025 clause in a live harness; native `/chal:optimize` invocation.
- How to revert: discard the working-tree changes and delete `skills/optimize/`, or after a commit revert it to restore `2a96ace`. The public paper-moon repository is separate and is not removed by that.

## 2026-12-10 — 0.11.1: D027 usage-limit fallback sessions

- Scope: branch `tipsy-kereru/disk-gate-scope` at `5d34aea` (`0.11.0`, tagged `v0.11.0`), uncommitted working tree. D027: optional `worker fallback` and `reviewer fallback` rows in `harness` (8,187 bytes), one paragraph in `run`'s failure-recovery section, one sentence in the workflow guide, the README row, D027 and the changelog. Version `0.11.1`. The workflow stateDiagram, the Lean model and its recorded hash did not change.
- WSL Ubuntu 24.04: `bash -n install.sh` exit 0; `scripts/verify.py` exit 0, PASS (418 links, 22 skills, D021 budgets, D022 diagram sync); `scripts/test_install.py` exit 0, 73 tests OK (skipped=1).
- Isolated upgrade in a temporary directory, with the old package taken by `git archive v0.11.0` and a project `AGENTS.md` that already held a harness block with a `worker fallback` row: the `0.11.0` install exited 0; the `0.11.1` `--check` exited 1; the `0.11.1` install and its `--check` exited 0; the project declares `Chaldea version: 0.11.1`, the `worker fallback` row is still present once, 22 skills are installed, the installed `run` carries the fallback paragraph and the installed `harness` links to it at `chal-run/SKILL.md#mailbox-resumption-and-failure-recovery`.
- Review round 1 (independent, read-only subagent) on `5d34aea` plus the dirty tree: CONDITIONAL PASS. It did not rerun the suites. Fixed:
  - R1-1 (medium): the fallback was launched before the stopped session was confirmed stopped, so a session that retried by itself could write into the same worktree. `run` now confirms idle and no self-retry first, reports BLOCKED otherwise, retires the stopped session and only then launches the fallback as a new managed workstream.
  - R1-2 (medium): the example block put the worker fallback on the reviewer's harness and model, and only `reviewer fallback` was bound by the reviewer rule. The example uses another harness, and the rule binds every reviewer and worker row, fallbacks included.
  - R1-3 (medium): dispatches after a fallback were undefined. Later dispatches for that role in the run stay on the fallback row until the user says otherwise; "also stops" means a session launched from the fallback row.
  - R1-4 (low): continuing without an answer rested on an approval stated only in D027. `run` limits it to the launch authority recorded rows already have; D027 says the row adds none.
  - R1-5 to R1-7 (low): the failing checks are named and linked, the reset time is "if shown" in both places, and the workflow guide has a matching sentence.
  - R1-8 (nit, not changed): "a different quota" is not validated; a fallback on the same quota stops at once and ends in BLOCKED.
- After the fixes the three checks above were rerun on the final tree with the same results (exit 0, 421 links, 73 tests OK, skipped=1) and the isolated upgrade was repeated with the same observations. No second review round was run on the fixes.
- Not done: no behaviour run of the new text, and no live usage-limit stop or fallback launch in any harness. Discovery and loading of `0.11.1` in a live harness were not checked.

## 2026-12-10 — 0.11.2: D028 approval mode for launched sessions

- Scope: branch `tipsy-kereru/disk-gate-scope` at `276f5f2` (`0.11.1`, tagged `v0.11.1`), uncommitted working tree. D028: an optional `approval: auto` or `ask` row and a last question in `harness` (8,183 bytes, after cutting the Korean request example and one duplicated commit-authority sentence), an approval-mode passage in `run`'s launch paragraph, one sentence in the workflow guide, the README row, D028 and the changelog. Version `0.11.2`. The workflow stateDiagram, the Lean model and its recorded hash did not change.
- WSL Ubuntu 24.04: `bash -n install.sh` exit 0; `scripts/verify.py` exit 0, PASS (427 links, 22 skills, D021 budgets, D022 diagram sync); `scripts/test_install.py` exit 0, 73 tests OK (skipped=1); `git diff HEAD --check` exit 0.
- Isolated upgrade in a temporary directory, with the old package taken by `git archive v0.11.1` and a project `AGENTS.md` that already held a harness block with an `approval: auto` row: the `0.11.1` install exited 0; the `0.11.2` `--check` exited 1; the `0.11.2` install and its `--check` exited 0; the project declares `Chaldea version: 0.11.2`, the `approval: auto` row is still present once, 22 skills are installed, the installed `run` carries the approval-mode passage and the installed `harness` carries question 7.
- Not done: the owner asked for the change, commit, tag and push, so no independent review ran. No behaviour run of the new text, no session launched in auto-approve mode, and no harness's auto-approve flag was checked. Discovery and loading of `0.11.2` in a live harness were not checked.

## 2026-12-11 — 0.11.3: D029 usage checks and Artificial Analysis rankings in harness selection

- Scope: branch `tipsy-kereru/disk-gate-scope` at `2eebaf1` (`0.11.2`, tagged `v0.11.2`). D029: five-step discovery, login/usage verification (including multi-family models and per-group quotas such as Gemini and Claude/GPT in `agy`), public Artificial Analysis leaderboard read (`https://artificialanalysis.ai/leaderboards/models`), usage/ranking-backed coordinator/worker/model-vendor-independent reviewer and separate-quota-group fallback recommendations, and local-only lookup boundary in `skills/harness/SKILL.md` (`8,176` UTF-8 bytes under the `8,192`-byte leaf ceiling; description `205` chars under `256`), plus `README.md`, `docs/DECISIONS.md` (D029), `CHANGELOG.md`, this verification record, and package version bump to `0.11.3`. No change to `install.sh`, `scripts/`, `formal/`, the `chaldea-harness` schema, or the workflow stateDiagram/Lean model.
- Local host observations (Windows 11, read-only `--version`/`--help`, `agy models`, redacted `agy usage --json`, and public HTTP GET):
  - `omp/19.4.3`: exposes `omp models ls --no-extensions --json` and `omp usage --redact --no-extensions --json`.
  - `agy 1.5.28`: exposes `agy login --status`, `agy models` (both Gemini and Claude model IDs: `gemini-4-neon-*`, `gemini-4-carbon-*`, `gemini-4-hydrogen-*`, `gemini-pro-orchestrator*`, `claude-opus-5-5-*`, `claude-sonnet-5-5-*`), and `agy usage --json` (separate weekly and 5-hour quota groups for `Gemini Models` and `Claude and GPT models`).
  - `claude 2.1.332` (`claude auth status`) and `codex-cli 0.172.0` (`codex login status`): confirmed no standalone non-interactive CLI usage subcommand (`/usage` and `/status` are TUI-only).
  - `https://artificialanalysis.ai/leaderboards/models`: HTTP `200 OK`, prerendered HTML table (`210` `<tr>` rows) with columns `Model`, `Artificial Analysis Intelligence Index`, `Cost per Task USD`, `Time per Task Minutes`, `First Answer Token (s)`, `Context Window`.
- Independent read-only review (subagent):
  - Round 1 on `2eebaf1` plus dirty tree (`git diff HEAD` SHA-256 `37f084ca…a57e53`, `skills/harness/SKILL.md` SHA-256 `74c3c5ec…5f1e5f`, `8,182` bytes): **PASS** (`0` findings across safety-invariant preservation, trust-boundary/security review, verification-criteria protection, local CLI `--help` re-check, and `wsl python3 -B scripts/verify.py` exit 0).
  - Round 2 on the owner's `agy` multi-family/per-group quota addition (`git diff HEAD -- :!docs/VERIFICATION.md` SHA-256 `9db12c04…c9203`, `skills/harness/SKILL.md` SHA-256 `bf26f9d7…4386ae`, `8,176` bytes): **PASS** (`0` findings across line-by-line safety-invariant preservation, `agy` per-group quotas and model-vendor reviewer independence, fallback contract compatibility with `run`, cross-document consistency, and `wsl python3 -B scripts/verify.py` exit 0).
- WSL Ubuntu 24.04 on the final `0.11.3` tree: `bash -n install.sh` exit 0; `python3 -B scripts/verify.py` exit 0, PASS (32 deliverables, 432 package relative links, 22 skills, plugin manifests, D021 budgets, D022 diagram sync, Bash syntax, diff whitespace, seeded SHA-256); `python3 -B scripts/test_install.py` exit 0, 73 tests OK (skipped=1, native Windows junction test); `git diff --check` exit 0; 0 CRLF files across all 34 modified tracked files.
- Isolated upgrade in a temporary directory (WSL Ubuntu 24.04, baseline from `git archive v0.11.2`, project `AGENTS.md` containing a `chaldea-harness` block): `0.11.2` install exit 0; `0.11.3` `--check` exit 1; `0.11.3` upgrade exit 0; `0.11.3` `--check` exit 0; `Chaldea version: 0.11.3`; 22 skills installed; `chaldea-harness` block SHA-256 unchanged; installed `chal-harness/SKILL.md` contains `artificialanalysis.ai/leaderboards/models`, `Gemini and Claude/GPT`, `different model vendor`, and rewritten portable links `../chal-verify/SKILL.md#browser-selection--prefer-aside-and-lightpanda` and `../chal-run/SKILL.md#mailbox-resumption-and-failure-recovery`.
- Not verified: live authenticated execution of `omp usage` / `claude auth status` / `codex login status` (and whether live `omp usage` refreshes expired OAuth tokens on disk); end-to-end interactive 5-step `chal:harness` session run; live harness discovery/loading of `0.11.3` (no home installation or release tag performed).
- How to revert: revert the `0.11.3` commit on `tipsy-kereru/disk-gate-scope` to restore `2eebaf1`.

## 2026-12-11 — 0.11.4: D030 run-end, coordinator, process-level, and confirmed stale session cleanup

- Scope: branch `tipsy-kereru/disk-gate-scope` at `d02072e` (`0.11.3`). D030: extend D023 session retirement in `skills/run/SKILL.md` (`20,765` B), `skills/recovery/SKILL.md` (`5,982` B), `skills/route/SKILL.md` (`10,513` B), `docs/workflow.md`, `README.md`, `docs/DECISIONS.md` (D030), `CHANGELOG.md`, this verification record, and package version bump to `0.11.4` (all 22 skills `174,999` / `180,224` B after trimming pure leaf restatements in `run` per D021). No change to `install.sh`, `scripts/`, `formal/`, `.github/`, or the workflow `stateDiagram-v2`/Lean model.
- Local CLI observations (Windows 11, read-only `--version`/`--help` and bundled `orca skills get orchestration`):
  - `orca 1.4.302`: verified `orchestration run-list`, `worker-list` (`scope.source`, `--run`, `--include-remote`, persistent `released`/liveness records), `worker-release` (`retained`/`release_pending`/`release_unknown`/`already_released`), `worker-stop` (`closed_agent_terminal`/`stop_unknown`, helper cleanup, unsupervised `orchestration dispatch` fenced without process close), `worker-show`, `terminal list --include-visual-layouts`, and `terminal close --tab`.
  - `claude 2.1.332`: verified `agents --json [--all]` (includes active interactive sessions and completed `exited` background sessions), `stop <id>` (stops background session without removing worktree), and `rm <id>` (deletes worktree).
  - `omp/19.4.3`: verified `ps list --plain --json [--dir=<path>] [--all]`, `ps stop <name>`, and `ps kill <name>`.
- Independent read-only review (subagent, general + `chal:security-review`):
  - Round 1 on `d02072e` plus dirty tree (`git diff HEAD` SHA-256 `3051ca55…00db5`, before restatement trim): **REQUEST CHANGES** (`4` MAJOR, `1` MINOR). Also `scripts/test_install.py` failed 1 test (`test_same_skill_size_and_description_failures_are_both_reported`) because total skills `177,947` B left less than the `+5,080` B padding headroom needed when `risk` is padded to `8,193` B. Fixed all 6 items:
    - `D030-R1-01` (major): separated `worker-start` supervised dispatches (`worker-release`/`worker-stop`; never double-run `terminal close` on `closed_agent_terminal`/`release_pending`/`release_unknown`) from context-only `orchestration dispatch` terminals (still closed via `terminal close`), separated live-list drop vs persistent-view `released`/`exited`/stopped exit checks, and marked `release_pending`, `unverifiable` liveness, and `retained` without terminal close as unconfirmed.
    - `D030-R1-02` (major): in `recovery`, excluded interactive user sessions from `claude agents --json --all`, marked `exited` rows report-only, required immediate pre-close PID/session identity and state re-verification (skip and re-ask if drifted or busy), and replaced current-run ownership with confirmed prior-run identity.
    - `D030-R1-03` (major): in `recovery`, added `worker-list` `scope.source` check + `run-list` + `worker-list --run <run_id>` (`--include-remote` if paired) and worktree-scoped/filtered `omp ps` listing.
    - `D030-R1-04` (major): separated terminal escalations (full sweep) from resumable blocker/missing-environment escalations (keep clearance/resume sessions with reason in `context_end`).
    - `D030-R1-05` (minor): required `orca terminal list --include-visual-layouts --json` before `--tab`, and anchored target ownership and `auto-exit/run-only` mode to trusted launch/host or parent dispatch metadata.
    - D021 headroom: trimmed pure leaf restatements in `run` (pointing to `context` and `verify` leaves per D021, preserving every rule and MIT attribution) to bring all 22 skills to `174,999` B without changing ceilings or tests.
  - Round 2 on `d02072e` plus updated dirty tree (`git diff HEAD` SHA-256 `73fa6147…44176`, `skills/run/SKILL.md` SHA-256 `87dd7164…1ecd96`, `skills/recovery/SKILL.md` SHA-256 `2bcdb332…52d5cd4`, `skills/route/SKILL.md` SHA-256 `029f4376…df9fd27c`): **PASS** (`D030-R1-01`..`D030-R1-05` all `fixed`, `0` new findings, D021 trim verified lossless, `wsl python3 -B scripts/verify.py` exit 0).
- WSL Ubuntu 24.04 on the final `0.11.4` tree: `bash -n install.sh` exit 0; `python3 -B scripts/verify.py` exit 0, PASS (32 deliverables, 445 package relative links, 22 skills, plugin manifests, D021 prose budgets, D022 formal-model diagram sync, Bash syntax, diff whitespace, seeded SHA-256); `python3 -B scripts/test_install.py` exit 0, 73 tests OK (skipped=1, native Windows junction test); `git diff --check` exit 0; 0 CRLF files across all 34 modified tracked files.
- Isolated upgrade in a temporary directory (WSL Ubuntu 24.04, baseline from `git archive d02072e`, project `AGENTS.md` containing a `chaldea-harness` block): `0.11.3` install exit 0; `0.11.4` `--check` exit 1; `0.11.4` upgrade exit 0; `0.11.4` `--check` exit 0; `Chaldea version: 0.11.4`; 22 skills installed; `chaldea-harness` block SHA-256 unchanged; installed `chal-run/SKILL.md` and `chal-recovery/SKILL.md` carry rewritten portable links (`../chal-recovery/SKILL.md#session-recovery-and-return`, `../chal-run/SKILL.md#orca-dispatch-and-agent-execution`) and the Round 2 fixes (`worker-start`, `--include-visual-layouts`, `re-verify identity and state`).
- Not verified: live stop/release/kill execution against active `orca`/`claude`/`omp` sessions or OS processes; live end-to-end multi-session run or interactive stale-session confirmation flow; live harness discovery/loading of `0.11.4` (no home installation performed).
- How to revert: revert the `0.11.4` commit (and delete tag `v0.11.4` only if separately approved) to restore `d02072e`.

## 2026-12-11 — 0.11.5: D031 Orca ADE default session tabs and new-coordinator tab-switch guidance

- Scope: branch `main` at `c56665e` (`0.11.4`, tagged `v0.11.4`). D031: keep `skills/harness/SKILL.md` (`8,189` / `8,192` B) non-launching while checking Orca CLI readiness via `orca status --json` and preferring `orca agent installed --json` launch IDs when Orca is active; update `skills/run/SKILL.md` (`20,785` / `28,672` B) to default to visible Orca ADE session tabs and print a shell-quoted manual `<resolved-orca> terminal switch --environment <local-or-env> --terminal <handle>` command (or receipt Orca session ID for chat launches) when creating a new coordinator session in ready Orca; update `docs/workflow.md`, `docs/DECISIONS.md` (D031), `CHANGELOG.md`, this verification record, and package version to `0.11.5` (all 22 skills `175,032` / `180,224` B). No change to `install.sh`, `scripts/`, `formal/`, `.github/`, or the workflow `stateDiagram-v2`/Lean model.
- Local CLI observations (Windows 11, read-only `--version`/`--help` and read-only `orca status --json` / `orca agent installed --json`):
  - `orca 1.4.302`: verified `status --help` and live `orca status --json` (`result.app.running = true`, `result.runtime.reachable = true`, `result.runtime.state = "ready"`, `result.caller` omitted outside an Orca tab), `terminal switch --help` (`--environment <selector>`, `--terminal <handle>`, note that agents run it only when the user asked to switch), `terminal create --help`, `agent launch --help` (`--surface chat|terminal`, `--focus`), `agent installed --json`, `chat --help` (no `chat switch`), and the installed `orca-cli` skill stub (`ORCA_CLI_COMMAND`, `orca-dev` gated on `ORCA_DEV_REPO_ROOT`, `orca-ide` on Linux, no silent fallthrough).
- Independent read-only review (subagent, general + `chal:security-review`):
  - Round 1 on `c56665e` plus dirty tree (`git diff HEAD` SHA-256 `310bc7e0…5f8d2`): **REQUEST CHANGES** (`2` MAJOR, `1` MINOR; prose tightening audited lossless). Fixed all 3 findings:
    - `D031-R1-01` (major): checked Orca readiness via `app.running` and `runtime.reachable`/`state`, marking `caller.orcaSessionId` optional (present only inside an Orca session).
    - `D031-R1-02` (major, security): anchored `<resolved-orca>`, `--environment` (preferring IDs over free-form names), and `<handle>` / chat session ID solely to trusted host resolution and the launch receipt (never untrusted logs, worker text, files or memory), with shell-quoting for paths/selectors containing spaces or special characters.
    - `D031-R1-03` (minor): gated `orca-dev` on `ORCA_DEV_REPO_ROOT` and added `no silent fallthrough`.
  - Round 2 on `c56665e` plus updated dirty tree (`git diff HEAD` SHA-256 `97a89021…513ee`, `skills/harness/SKILL.md` SHA-256 `6de7d5af…978e`, `skills/run/SKILL.md` SHA-256 `d542c67e…fbb86`): **PASS** (`D031-R1-01`..`D031-R1-03` all `fixed`, `0` new findings, `wsl python3 -B scripts/verify.py` exit 0).
- WSL Ubuntu 24.04 on the final `0.11.5` tree: `bash -n install.sh` exit 0; `python3 -B scripts/verify.py` exit 0, PASS (32 deliverables, 452 package relative links, 22 skills, plugin manifests, D021 prose budgets, D022 formal-model diagram sync, Bash syntax, diff whitespace, seeded SHA-256); `python3 -B scripts/test_install.py` exit 0, 73 tests OK (skipped=1, native Windows junction test); `git diff --check` exit 0; 0 CRLF files across all 34 modified tracked files.
- Isolated upgrade in a temporary directory (WSL Ubuntu 24.04, baseline from `git archive v0.11.4`, project `AGENTS.md` containing a `chaldea-harness` block): `0.11.4` install exit 0; `0.11.5` `--check` exit 1; `0.11.5` upgrade exit 0; `0.11.5` `--check` exit 0; `Chaldea version: 0.11.5`; 22 skills installed; `chaldea-harness` block SHA-256 unchanged; installed `chal-harness/SKILL.md` carries `orca status --json` and rewritten link `../chal-run/SKILL.md#orca-dispatch-and-agent-execution`; installed `chal-run/SKILL.md` carries `runtime.reachable`, `shell-quoting`, `ORCA_DEV_REPO_ROOT`, and `terminal switch --environment`.
- Not verified: live `orca agent launch`, `orca terminal create`, or `orca terminal switch` execution against an Orca window; live harness discovery/loading of `0.11.5` (no home installation performed).
- How to revert: revert the `0.11.5` commit on `main` (and delete tag `v0.11.5` only if separately approved) to restore `c56665e`.

## 2026-12-12 — 0.12.0: D032 Optional single-host unattended orchestration runtime (Issue #9)

- Scope: branch `main` at `37b048d` (`0.11.5`, tagged `v0.11.5`). D032: add Lean 4 unattended runtime model (`formal/ChaldeaFormal/Runtime.lean`, `RuntimeTrace.lean`, `--runtime` / `--runtime-single` in `formal/Main.lean`, 13 runtime fixtures), optional Python 3.9+ stdlib/SQLite run manager (`runtime/chaldea_runtime/` with `store.py`, `scheduler.py`, `decisions.py`, `disk_gate.py`, `process_fence.py`, `supervisor.py`, `trace_export.py`, `orca_bridge.py`, `cli.py`, and `claude`/`codex`/`agy` headless adapters + preflight), `runtime/tests/` (42 tests), `runtime/experiments/run_experiments.py` (4 Issue #9 synthetic-repo experiments with Lean replay), `docs/unattended.md`, `docs/DECISIONS.md` (D032), `docs/workflow.md` pointer, `docs/ROADMAP.md`, `README.md`, `skills/run/SKILL.md` (`20,515` / `28,672` B), `skills/recovery/SKILL.md` (`6,130` / `8,192` B), `.github/workflows/verify.yml`, `CHANGELOG.md`, this verification record, and package version `0.12.0` (all 22 skills `174,910` / `180,224` B; synthetic newer-version fixtures in `scripts/test_install.py` bumped `0.12.0 -> 0.13.0` matching `5d34aea`). Untouched: `install.sh`, `scripts/verify.py`, `formal/ChaldeaFormal/Run.lean`, `docs/workflow.md` `stateDiagram-v2`, `skills/harness/SKILL.md` (`8,189` / `8,192` B), `references/`, and user `temp/`.
- Formal proofs, fixtures, and mutants (Windows 11, Lean 4):
  - `lake build` exit 0 (20 jobs, 0 warnings, 0 `sorry`); `chaldea-trace.exe fixtures expected.json` exit 0 (20/20 coordinator fixtures, 0 failures); `chaldea-trace.exe --runtime fixtures/runtime expected-runtime.json` exit 0 (13/13 runtime fixtures, 0 failures).
  - Isolated 10 single-rule mutants (`M1`..`M10` against `Runtime.lean`): **10/10 killed** (9 by Lean proofs, `M3` by `restart-and-stale-epoch` fixture).
- Runtime unit tests, subprocess-CLI experiments, live preflight, and live Gemini (`agy`) E2E + CLI dry run (Windows 11):
  - `python3 -B -m unittest discover -s runtime/tests -v` exit 0 (42/42 OK, including Lean `--runtime-single` trace replays and real subprocess timeout/`StaleEpochError` PID cleanup).
  - `python3 -B runtime/experiments/run_experiments.py --mode subprocess-cli --stability-seconds 0.05` exit 0 (4/4 PASS, all Lean `--runtime-single` replays `firstDivergence: null`).
  - Live read-only `--check-auth` preflight (`--harness all --role worker/reviewer --check-auth`): exit 0 (`claude`, `codex`, `agy` all `ok: true`).
  - Live Gemini E2E (`python3 -B runtime/experiments/run_experiments.py --mode live --live-harness agy --agy-model gemini-4-hydrogen-low --agy-effort low --stability-seconds 5.0`): exit 0 (`exp1_normal` PASS, 0 prompts, 2 turns, distinct worker/reviewer sessions, Lean replay `firstDivergence: null`; `exp2`..`exp4` PASS).
  - Isolated CLI dry run (`preflight` → `start` → `status` → `resume` with real `agy` worker + 5.0s disk gate + DoD + independent `agy` reviewer → `status` → `export-trace` → `chaldea-trace --runtime-single`): exit 0, `firstDivergence: null`, `PROTECTED.txt` untouched, main repo unchanged.
- Independent read-only reviews (subagents, `chal:review` + `chal:security-review`):
  - Core D032 milestone: Round 1 (`REQUEST CHANGES`, 9 findings `R1-01`..`R1-09` fixed) → Round 2 (`REQUEST CHANGES`, 3 findings `R2-01`..`R2-03` fixed) → Round 3 final **PASS** (`0` open findings).
  - Follow-up `agy` adapter & live Gemini E2E milestone: Round 1 (`REQUEST CHANGES`, 5 findings `AGY-R1-01`..`AGY-R1-05` + `agy login --status` operational note fixed) → Round 2 final **PASS** (`0` open findings, `git diff HEAD` SHA-256 `f2709f6a…21f2`).
- WSL Ubuntu 24.04 on the final `0.12.0` tree: `bash -n install.sh` exit 0; `python3 -B scripts/verify.py` exit 0, PASS (32 deliverables, 479 package relative links, 22 skills, plugin manifests, D021 prose budgets, D022 formal-model diagram sync, Bash syntax, diff whitespace, seeded SHA-256); `python3 -B scripts/test_install.py` exit 0, 73 tests OK (skipped=1, native Windows junction test); isolated `v0.11.5 -> 0.12.0` upgrade and fresh `--skills-dir` install verified; `git diff --check` exit 0; 0 CRLF files.
- Not verified: live `--mode live --live-harness claude-codex` E2E; adversarial outbound-network escape tests against `agy --sandbox`; native macOS/Linux runtime host runs (covered statically and wired into CI); live harness discovery/loading of `0.12.0` (no home installation performed).
- How to revert: revert the `0.12.0` commit on `main` (and delete tag `v0.12.0` only if separately approved) to restore `37b048d`.
