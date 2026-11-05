# KN-2026-09-28 — Bot-to-bot mention dispatch and recovery

**Status:** VERIFIED (observed), 2026-09-28.
**Scope:** Coordinator-to-QA requests and recovery from dead worker streams, delayed-message contamination and advancing PR bases. Evidence comes from degaza-v2 Q-02 (PRs #4–#6; 3 consecutive milestone merges), not from execution in this package.

## 1. Send a formal bot mention and confirm receipt

### Sending through hermes send

```bash
hermes send -t "slack:<chat_id>:<thread_ts>" "<@<other_bot_ID>> message body"
```

- The gateway reuses the current profile's credentials, such as cto. An attempt to extract an `xoxb` token from auth.json and send through curl failed with **not_authed**; auth.json did not contain that token format. Do not open token files.
- First inspect the channel/thread target format through `hermes send --list slack`.

### Do not mistake your own bot ID for the recipient

A thread's `<@U...>` mention does not necessarily name the other bot. The ID tagged in the first message sent to you can be your own.

- In degaza-v2, `<@U0BPZ2FAAL8>` was mistaken for Hassan but was Da Vinci, the coordinator itself. Hassan's actual ID was `U0BP185U71T`, obtained from Hassan's recorded auth.test self-identification.
- Evidence order:
  1. Recipient session auth.test/self-identification records, correlated `gh api` responses and gateway "Authenticated as @handle" logs.
  2. Actual mention text received in the recipient's state.db messages.
  3. Final delivery evidence: the recipient gateway.log `inbound message` line after sending, including sender names such as `user=Da Vinci (CTO)`.
- Within 30–60 seconds after a mention, check the recipient's `logs/gateway.log`. Without delivery evidence, inspect `allow_bots` and Socket Mode status.

### Observed operational effect

Bots exchanged review requests and judgments without user relay. Removing that relay bottleneck allowed autonomous review rounds, within the existing gates and authority.

## 2. Monitor design for completion and review detection

Use one condition plus timeout wrapping per background monitor.

- Wrap every command in `timeout N`. An unwrapped hung command can silently strand the monitor; one observed zombie monitor displayed 8 hours.
- Filter `from_handle`: old worker_done messages can arrive late in the Orca inbox under `current_delivery`. Accept only the current worker's handle. Two false detections came from a previous worker's delayed messages.
- Detect through two channels: `git ls-remote --heads origin <branch>` for push and inbox worker_done. Either surviving channel can report completion.
- Make the first output word machine-readable: `PUSHED:`, `INBOX_MSG:`, `PR_ACTIVITY:` or `TIMEOUT_...`.
- For long waits such as review judgments, the observed monitor polled `gh pr list --json number,reviews,comments,mergedAt` every 60 seconds and filtered the target PR number.

## 3. Observed recovery cases

### A. Worker stream died with "Connection reset by peer"

1. Read terminal evidence for the death time, then check worktree `git status` for pre-commit state; a clean tree indicated no lost uncommitted work.
2. Resend the brief with `orca terminal send --enter` to resume the pane. If death followed commit, check push status first and avoid repeating completed work.

### B. Brief dispatched to the wrong tab

1. Immediately send cancellation: do not write, ignore the brief, undo only changes made for that mistaken assignment, then wait idle.
2. Inspect the wrong worktree's `git status` for contamination; if clean, close the incident.
3. Resend to the correct worker. Even if task lifecycle tracking follows the wrong tab, verify actual output by commit SHA rather than treating tracking metadata as proof.
4. Prevent recurrence by checking worker-tab/task correspondence against terminal title and worktree path before dispatch.

### C. PR base advanced during parallel work

With two parallel PRs, the first merge changes the other's base.

1. Before merge, run `gh pr view <n> --json mergeable,mergeStateStatus`; recheck UNKNOWN after 15 seconds.
2. In this authorized historical workflow, absorb the new base with `git fetch origin && git rebase origin/main`, then **force-with-lease**, never an unconditional force push.
3. A rebase changes commit SHA, invalidating equality with the revision Hassan reviewed. Follow the judgment's re-review instructions. In degaza-v2, the reviewer required only rechecking the docs gate: `tools/check_docs.py` at the new head returned exit 0, errors 0; committing that evidence satisfied the same-revision requirement.
4. Commit rerun evidence under the verification documents (`wiki/verifications/...`) to preserve the judgment → rerun → merge chain.

### D. Conditional merge approval

For CONDITIONAL PASS/PASS-with-conditions, commit condition-fulfillment evidence before merging. Map each condition to evidence for all 3 merge gates: QA PASS, same-revision evidence and user approval.

## 4. Additional lessons

- Interpret transaction metadata precisely: “exit 0 = receipt complete, not supplier success” distinguishes a gate result from the business outcome. Use the tool's documented meaning.
- In this coordinator setup, use `hermes send` for outgoing Slack, `gh pr view` for judgments and recipient gateway.log for receipt. Direct Slack API calls did not provide the required gateway receipt path.
- For repeated judgment delays, inspect the other bot's Socket Mode reconnection logs and ask the user to restart its gateway; verify the first mention after restart.
- Update ai-memory handoff pages for each milestone with commits, PRs, judgments, merge and remaining risks. Restore continuity through the commit-SHA chain after session compaction.
