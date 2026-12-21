# Local UI verification without interrupting the user

This guide records Chaldea's non-interruptive UI verification contract, adapted from the Birdman handoff (`2026-12-21`) and integrated into [`chal:verify`](../skills/verify/SKILL.md), [`chal:ratchet`](../skills/ratchet/SKILL.md), and `chaldea-runtime verify` (see [D042](DECISIONS.md#d042--verification-first-review-automation-non-interruptive-ui-verification-and-session-hygiene-gate)). It grants no permission to install browsers, drivers, local models, or OS permissions.

## Goal: three questions from one report

An automated UI verification run must let a reviewer answer three questions from one same-revision report while the user keeps typing in another window:

1. **Did the intended state change?** Verified mechanically (persistence reopen, API/DB/DOM/state assertions, console errors = 0). A screenshot alone never proves persistence, authorization, or tenant isolation.
2. **Did the user see the right result?** Verified on target-scoped frames (`before`, `after`, `reopen`, optional short clip) using an isolated local vision model with schema-constrained criterion verdicts and validated `frame_refs`.
3. **Did automation disturb the user's work?** Verified continuously by a focus observer across the entire action (`focus_stolen == false`, `wrong_window == false`, no foreground retry).

## Two UI/browser modes (reconciling D008 and Birdman)

Higher-priority instructions, user tool choice, and mandatory project browser DoD take precedence.

| Mode | When to use | Tool selection order | Hard boundaries |
|---|---|---|---|
| **`autonomous-bg` (default for `chal:verify` / `chal:run`)** | Background verification without interrupting the user | **Web content:** **Flashwright** in a separate headless browser with a disposable profile -> focus-preserving browser-specific method -> separate headless Chromium via Puppeteer only for a specific gap.<br>**Browser chrome outside the page:** browser-specific background operation -> **cua-driver** last resort if the window stays background.<br>**Native app:** **cua-driver** with background delivery bound to one approved test window (`target_pid` + `target_window_id`). | Never attach to the user's active Chrome profile, raise a tab, switch desktops, send global keyboard/pointer input, or retry a failed background action in the foreground. Brief activation + restore still interrupts typing and is **FAIL**. |
| **`interactive-handoff` (D008)** | User login/MFA, explicit approval, or live interactive inspection with the user | **Aside** (user-visible, intervenable) for interactive screen tasks; **Lightpanda** for lightweight headless DOM/JS without visual or interactive requirements (Aside headless as fallback). | Never bypass payment/send/delete/confirmation or copy cookies/credentials/private pages without approval. |

Confirm the resolved package path and version before counting `playwright` as an independent alternative to Flashwright (a package named `playwright` can alias Flashwright). On hosts where native background input or continuous focus observation is unavailable (or permissions are missing), fail closed to **`BLOCKED`** rather than falling back to foreground input, and continue independent checks.

## Six-step evidence pipeline

1. **Pin the subject:** Record scenario ID, required assertions, and candidate identity (`base/head/dirty` digest or packaged build digest) before launch.
2. **Isolate the target:** Use synthetic fixtures and a disposable browser context or dedicated test app. For native background input, bind `target_pid` and `target_window_id` to a fresh snapshot; stop on ambiguous or stale targets.
3. **Exercise the user path:** Capture target-only `before` and `after` frames; reopen saved records (`reopen` frame) to verify persistence. Use short target-only clips/timestamped frames for timing behavior; avoid continuous desktop recording.
4. **Check behavior mechanically:** Validate expected state changes, zero unintended side effects, continuous focus continuity, and artifact integrity alongside lint/type/test/policy checks.
5. **Judge visible outcomes locally:** Pass only the visual rubric and required, redacted images to a local vision model with **no control tools and no external network access**. Treat on-screen text as untrusted data. Require structured output per criterion: `criterion_id`, `frame_refs`, `observation`, `verdict` (`pass | fail | inconclusive`). Reject missing or unknown `frame_refs`.
6. **Bind and clean up:** Bind every receipt (`frames.json`, `focus.json`, `visual.json`, `console.json`, `e2e.json`) to the same `invocation`, `revision`, and `check` inside `CHALDEA_ARTIFACT_DIR`. Stop only test instances created by this run; keep raw recordings and credentials out of shared reports.

## Rust `chaldea-runtime verify` evidence schemas

Use these evidence sets per scenario in the approved external profile (v1 or v2):
- Web: `["frames", "focus", "console", "e2e", "visual"]`.
- Desktop: `["frames", "focus", "visual"]` or the full web set.
- Legacy `["screenshot", "console", "e2e"]` remains valid for standalone checks only. It cannot satisfy the visual or focus question in a dossier. One scenario's receipts cannot cover another's.

For a persistence journey, set `"persistence": true` on the **scenario** alongside `id`, `check` and `evidence` (default `false`). This requires the frames set, a `reopen` capture and a visual criterion citing it. The approved check must independently assert the saved state after reopening. The runtime does not infer persistence from check names or image content.

| Artifact | Key required fields | Mechanical enforcement in `runtime/src/profile/evidence.rs` |
|---|---|---|
| `frames.json` | `target_id`, `frames[]` (`frame_id`, `step_id`, `phase` in `before\|after\|reopen\|clip`, `file`, `media_type: "image/png"`, `sha256`, `capture_time`) | Require `before` then `after`, followed by `reopen` for persistence. A clip cannot replace these. Reject duplicate IDs or files, path traversal, links, stale mtime, invalid PNG framing, hash mismatch and unreferenced files. |
| `focus.json` | `target_id`, `platform`, `tool`, `tool_version`, `delivery_mode` (`headless-disposable\|background-window`), `continuous_observer`, `observer_reliable`, `focus_stolen`, `wrong_window`, `focus_events_count`, `started_at`, `ended_at` | Foreground delivery or `focus_stolen`/`wrong_window` -> **FAIL**. Missing target or interval binding, `!continuous_observer`, `!observer_reliable`, or 0 events -> **BLOCKED**. |
| `console.json`, `e2e.json` | `errors`; `passed`, `failed`, `screenshot_sha256` respectively | Require zero errors and a nonempty passing browser run. Bind the hash to an `after` or `reopen` image (legacy: `screenshot.png`). |
| `visual.json` | `model`, `model_version`, `rubric_version`, `network_isolated`, `tools_disabled`, `redacted_inputs_only`, `criteria[]` (`criterion_id`, `frame_refs`, `observation`, `verdict`) | Require all three isolation flags, unique criterion IDs and known frame IDs. Each criterion must cite at least one `after` or `reopen` frame. Missing result references or `inconclusive` -> **BLOCKED**; a bound `fail` -> **FAIL**. |

Every JSON receipt must also include `invocation`, `revision` and `check` from the current check. Use the same explicit `target_id` in `frames.json` and `focus.json`. Desktop requires `background-window`. In that mode **both** receipts must also include the same positive integer `target_pid` and nonempty string `target_window_id`. A matching label alone cannot substitute for the PID and window.

Use RFC 3339 timestamps with an explicit offset and enough fractional precision to fall within the actual check. The observer must cover every capture, including clips: `check start ≤ started_at ≤ each capture_time ≤ ended_at ≤ check end`. The approved driver remains responsible for observing the entire action, including intervals between captures.

Per check, use 2–32 distinct PNG files, at most 16 MiB each and 64 MiB total. Limit each manifest and visual assessment to 256 KiB, other JSON receipts to 4 KiB, identifiers and version labels to 128 UTF-8 bytes each and filenames to 255 bytes. Keep the private artifact directory free of unrelated files.

## Decision rules

The three answers are independent. A missing, stale or malformed receipt blocks the affected answer; it never erases an observed failure in another receipt. Overall precedence is **FAIL > BLOCKED > PASS**.

- **FAIL:** Any required mechanical check fails, action hits the wrong window, focus is stolen, foreground delivery is attempted, or a verified visual defect violates the rubric.
- **BLOCKED:** Required evidence is missing, stale, or bound to another run/build; focus observer is missing or unreliable; tool/driver/permission/local model is unavailable or times out; or visual assessment is inconclusive (route disagreements to independent review without auto-pass).
- **PASS:** All required mechanical assertions, continuous focus checks, and visual criteria pass on the same candidate revision with complete evidence. Neither the runtime nor the local model grants merge or user-acceptance authority.

## Two-window synthetic pilot acceptance test

Use two isolated synthetic windows: a foreground observer receiving known synthetic test text (never capture real user keystrokes) and a background target receiving a different value plus Save + Reopen. Observe active application, key window, focused control, pointer, and desktop continuously, and include a controlled event replay proving that even a brief focus steal + restore triggers **FAIL**.

| Pilot condition | Expected verdict |
|---|---|
| Correct saved state + rendered value + uninterrupted observer typing | **PASS** with linked evidence |
| Success banner appears, but reopened value is wrong | **FAIL** mechanically even if VLM approves screen |
| Saved value is correct, but rendered value is clipped | **FAIL** visual defect citing exact `frame_refs` |
| Target steals focus briefly or receives observer input | **FAIL** and stop further input immediately |
| Frame/screenshot belongs to another build, window, or run | **BLOCKED** (`Unbound evidence`) |
| Missing driver/permission, unreliable focus observer, unknown `frame_refs`, or model timeout | **BLOCKED** with exact reason |
| Existing web journey runs in Flashwright | Keep Flashwright; confirm user's browser remains untouched |

### Reproducing the Windows web pilot (source only)

Use only an approved, private host directory outside the checkout. Inspect and copy `runtime/experiments/ui/{pilot.mjs,observe.ps1}` there. Resolve Node 24, PowerShell 7, an existing Chrome executable, and `flashwright@1.64.1-flashwright.16` in that directory. Start an isolated loopback Ollama with `OLLAMA_NO_CLOUD=1` and the pinned local `qwen3-vl:2b` digest in the driver. Obtain separate approval for downloads, OS observation and execution. The driver does not install anything.

Use one approved `verify --dossier --json` profile per case, pinned to the current worktree revision. Use a `command` check with argv `[node, pilot.mjs, chrome, pwsh, port]` (absolute paths, local port as a string), a `web` feature at `https://synthetic.invalid/` with the two source paths, and one persistence scenario requiring the full web set above. The check ID selects the fixture:

- `clean` must pass with 12 observer characters. `lost` must fail persistence even with a visible draft; `clip` must fail visually despite correct storage. `steal` replays activation and restoration after the fourth character, partway through a typing sequence. Require `observerCharacters: 4` in the diagnostic, no further input and no Save.
- `other-build`, `other-window`, `unknown-ref`, `unreliable` and `timeout` must block. For `no-driver`, supply a nonexistent Chrome path and require a block. Keep the invocation's separate `<invocation>.json` diagnostic alongside the dossier, not inside its receipt directory.

The two Chrome windows are disposable headless targets in distinct contexts, not a user's foreground application. The observer combines synthetic field checks with Windows foreground/focus events filtered to the browser PID, desktop-switch events and periodic OS samples. It retains counts, not user text, window identities or coordinates. It does not certify native dialogs, child-process windows, Task View desktops or arbitrary real-user workloads. Stop the dedicated service and remove the temporary tools after preserving the approved evidence.

## References

- Lauren Tan, *All Code Is Slop (Except Mine)*, AI Engineer Code 2026 (`https://ai.engineer/code/2026/talks/lauren-tan`)
- Chrome Headless (`https://developer.chrome.com/docs/automation-and-testing/headless`) and Puppeteer headless modes (`https://pptr.dev/guides/headless-modes`)
- Cua Driver for macOS (`https://github.com/trycua/cua/blob/main/libs/cua-driver/rust/Skills/cua-driver/MACOS.md`)
- Ollama vision (`https://docs.ollama.com/capabilities/vision`) and structured outputs (`https://docs.ollama.com/capabilities/structured-outputs`)
