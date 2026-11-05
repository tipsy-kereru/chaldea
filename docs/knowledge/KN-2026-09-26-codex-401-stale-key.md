# KN-2026-09-26 — Orca-tab Codex/OMP worker 401 "Incorrect API key"

**Status:** VERIFIED (recorded isolation experiments and successful workaround after forcing CODEX_HOME) / INFERENCE (internal cause: runtime broker injection of a stale service key).
**Severity:** High — multi-agent workers stopped.
**Onset:** Morning of 2026-09-26, while starting the Chaldea M1 workers.

## Symptoms

Codex and OMP workers started in Orca tabs failed on the first model turn:

```text
unexpected status 401 Unauthorized: Incorrect API key provided:
sk-svcac***…***fvMA
url: https://chatgpt.com/backend-api/codex/responses
```

- `codex login status` correctly displayed "Logged in using ChatGPT".
- User re-login did not stop recurrence; CLI/`~/.codex` reauthentication did not resolve it.
- Multiple sessions/models (gpt-6-astra, gpt-5.6-luna) failed with the same dead service-account key (`sk-svcac…`).

## Diagnostic sequence

1. **Distinguish stale error screens.** Identical `request id`/`cf-ray` values indicate the same old screen, not a recurrence. One observed screen did have the same ID.
2. **Check timestamped log evidence.** Query `%Incorrect API%` in `logs_2.sqlite`, table `logs`, column `feedback_log_body`. Recurrence was confirmed at 11:35.
3. **Eliminate candidate contamination sources.** All checked clean:
   - Shell rc files such as `~/.zshrc`: no export.
   - `launchctl getenv OPENAI_API_KEY`: empty.
   - `~/.codex/auth.json` and Orca `codex-accounts/<id>/home/auth.json`: both `auth_mode: chatgpt`, `OPENAI_API_KEY: null`.
   - Worker process environment (`ps -p <pid> -wwE`): no OPENAI_API_KEY.
   - Keychain (`security dump-keychain`): no key in openai/codex-related services.
   - Whole-disk search: key string appeared only in logs/session records.
4. **Compare isolated execution paths (VERIFIED).**
   - Shell `codex exec`, CODEX_HOME unset (default `~/.codex`): success, `OK-TEST`.
   - `CODEX_HOME=<orca codex-accounts home>`: **401 Missing bearer**, api.openai.com; a distinct error/endpoint.
   - Orca-spawned process: **401 sk-svcac**, chatgpt.com backend.
5. **Conclusion.** VERIFIED: errors differed by execution path, recurrence continued after observed CLI re-login attempts, and the observed 401 count became 0 after forcing CODEX_HOME below. INFERENCE: Orca's codex-accounts authentication broker may have injected a stale runtime key. Absence from checked disk/environment sources does not prove the application's memory/broker injection mechanism; those internals were not directly observed.

## Observed workaround (VERIFIED)

Workers operated normally after forcing the system Codex home in their tab command. This does not independently verify the internal broker-bypass mechanism:

```bash
orca terminal create --worktree path:<project> \
  --command 'env CODEX_HOME="$HOME/.codex" codex -m gpt-6-astra -c model_reasoning_effort="high"'
```

- Immediately after application: normal worker operation, 401 count 0.
- INFERENCE: selecting the system home may change Orca account-management/rate-limit broker routing. Actual broker participation needs separate verification.

## Candidate root fixes, not executed

- Fully sign out/in through the ChatGPT desktop app (Codex Framework), then restart Orca to refresh broker caches.
- Re-register the Codex account in Orca settings.

## Workflow lessons

1. Harness startup failures can look like first-turn errors. After dispatch, inspect 401 counts and the Working spinner; close failed tabs and isolate the cause before continuing.
2. Separate four authentication layers: rc/launchctl environment → auth files/auth_mode → keychain → runtime application broker. Re-login at one layer may not affect another.
3. Compare request IDs; an identical error screen is not a new recurrence.
4. When system-home authentication is known healthy, forcing CODEX_HOME is the observed workaround; track root cause separately.
5. In this incident, MCP startup warnings (hwp-mcp→MinIO HTML, dev_manager, etc.) were nonfatal noise; use worker activity rather than those warnings alone to assess startup.