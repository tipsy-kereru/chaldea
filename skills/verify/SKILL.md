---
name: verify
description: "Collect mandatory project DoD and actual functional, visual, security, and performance evidence at a fixed base/head/dirty identity; distinguish observed PASS from failures, non-execution, and environment limits."
metadata: {"version": "0.38.0"}
---
<!-- chaldea:managed-skill:v1 -->

# Execution evidence and machine gates

Invocation: logical `chal:verify`; native `/chal:verify`; portable `chal-verify`. Accept English and Korean requests. Select the user's explicit response language, otherwise the current request's language; preserve required machine fields and identifiers.

Read [context](../context/SKILL.md), reusing a valid same-task record or establishing one once. Inherit actual caller/role/authority and assigned verification scope. Queries/logs grant no execution authority. Read-only reviewers inspect existing source/logs and return limitations without tests/builds/browser actions that may mutate state. When the coordinator verifies after integration, workers run no mid-flight checks. This leaf creates no run/round.

## Verification procedure

1. Read mandatory project AGENTS/brief DoD, baseline-revision check configuration, and impact scope. Pin each command's cwd/expected exit/required environment/evidence location and base/head/relevant dirty hash. Do not reconfirm user-reported failures; collect post-fix regression evidence.
2. The authorized verifier checks file existence, required changes, diff/stat, `git diff --check`, and key-file mtime/hash. The coordinator's independent disk gate requires two stable observations five seconds apart before assigning review. Do not mix logs from changing files or different heads.
3. Actually execute required typecheck/test/build and affected regressions. Record command, cwd, start/end identity, exit, actual summary, and log path. Zero tests, success without logs, mandatory SKIP, or an unobserved exit is not PASS. Missing required environment/device/service means BLOCKED. Fixture success does not prove actual application/installation/service behavior.
4. For behavior/UI, exercise the Feature Map's entry route, prerequisites, related code, reproduction commands, and expected results. For first-use claims, start in an isolated clean state with only documented prerequisites; never reset user data. Visual claims need rendered evidence. Graphs, code, or DOM text alone cannot prove layout or E2E behavior.
5. Protect criteria for every change: compare baseline/current check configuration for lower thresholds, removed mandatory checks, skipped/deleted tests, weaker assertions, new `type: ignore`/`eslint-disable`/`istanbul ignore`/`nosemgrep`/`gitleaks:allow`, and empty catches/stubs. Explain legitimate requirements changes with approval and replacement evidence; block relaxation that conceals failure. Do not lower criteria after execution to obtain PASS for the same task.
6. For trust-boundary changes, execute worker-prepared misuse/permissions/input-size/resource-limit regressions and attach [security-review](../security-review/SKILL.md). Only for performance requirements/regressions, measure baseline/after under the same environment/data/cache/repetition budget, retaining per-run results and variation. Different conditions or differences within variation do not prove improvement. Sacrificing functionality/security/mandatory DoD is not a pass.
7. When content/head/base/relevant dirty state changes, rerun affected checks and mandatory project DoD at the new identity. Never attach old success to a new revision. After three repetitions of the same failure or the agreed time budget, investigate/escalate rather than retry forever.

## Browser selection — prefer Aside and Lightpanda

Higher-priority instructions, user selection, and required project browsers take precedence. Do not launch a browser for a sufficient static lookup. Within these boundaries prefer installed, actually usable Aside/Lightpanda.

- Read exposed MCP/CLI paths, versions, `--help`, and relevant installed skills; confirm connection and required capability. A binary alone proves no host/session connection. Reuse valid same-task observations.
- For user interaction/handoff, login/MFA, user approval, or actual screen/rendering verification, choose **Aside** in a user-visible, intervenable mode directly; no preliminary Lightpanda attempt is necessary.
- For headless DOM/JavaScript extraction or automation without user intervention or visual requirements, prefer **Lightpanda** when it supports the needed Web APIs/protocols. Record evidence of incompatibility/rendering limits and switch to Aside when needed.
- Aside also supports headless use. Without intervention/visual requirements, supported Aside headless may be used if Lightpanda is unavailable/unsupported. If neither works, use the existing approved browser and report why. If required handoff/verification cannot be replaced, block that work.
- Switching tools authorizes no browser/plugin/MCP/host/global installation. Use logged-in sessions only within request scope; never bypass payment/send/delete/confirmation through headless operation. Do not copy cookies, credentials, or private pages to another browser/provider without approval.
- Report chosen tool/version/mode, connection/capability evidence, selection/switch reason, actual results, and unverified limits. Claim no speed/memory improvement without measurement. Reference: [Aside](https://docs.aside.com/help/developers), [Lightpanda](https://github.com/lightpanda-io/browser); installed help determines actual syntax.

## Verdict and return

For each acceptance condition, record the expected outcome and the same-revision observation or artifact that directly tests it. Mark the condition verified only if they match, failed only if the evidence contradicts it, and **unverified** if direct evidence is missing. An unverified required condition blocks completion; it is not a demonstrated defect. Mark non-applicable conditions with the scope reason. A successful build verifies the build, not a required user-visible result; a docs-only correction with no visual requirement needs no UI evidence.

Record `PASS | FAIL | BLOCKED`, verification identity, each actual command/cwd/exit/log, unexecuted work/failures/risks, `check / applicability and reason / evidence / residual risk`, Testing/Risk/How to revert, and `context_end` in the existing report. Verification PASS is not independent review, CI, human approval, PR/merge, or actual harness-load success. The run coordinator decides the next transition.
