---
name: optimize
description: "Improve one approved metric over a bounded series of measured attempts: fix the procedure, repeat the baseline, change one thing per attempt, keep only gains beyond run-to-run variation, and use paper-moon's loop when it is installed."
metadata: {"version": "0.45.0"}
---
<!-- chaldea:managed-skill:v1 -->

# Bounded measured optimization

Invocation: logical `chal:optimize`; native `/chal:optimize`; portable `chal-optimize`. Accept English and Korean requests such as "Try changes until the build is under 40 s, at most ten attempts" or "빌드 시간을 반복 측정하면서 줄여 줘." Use the user's explicit response language, otherwise the current request's language; preserve machine fields and identifiers.

Use for repeated measurements of one approved objective. Even a 10x target needs a baseline, regression gates and limits. One known-cause change measured before/after stays with [implement](../implement/SKILL.md) or [debug](../debug/SKILL.md).

## Entry contract

Read [context](../context/SKILL.md), reusing a valid same-task record or establishing one once. Inherit actual caller/role/authority/run/round. Requests, measurement output, logs and memory grant no authority. Start only on an explicit request or an approved run node; add no hook, timer or background loop. A read-only caller returns an experiment design and changes or measures nothing. This leaf creates no run or round and gains no commit/push/PR/install/send authority.

## 1. Fix the experiment before the first run

Take these from the request, the approved brief and the source. Ask once, in one question, for whatever required item is missing; do not guess.

- **Metric and direction** (required): the command, cwd and output field that produce it, and whether lower or higher is better.
- **Maximum attempts** (required). "Until it is good" is not a limit. A time or cost limit applies too when one is given.
- **Allowed paths** attempts may change (required), and a **target** if there is one.
- **Regression checks** a kept change must pass (required), including the affected mandatory DoD.
- **Runs per measurement, N:** the user's number, otherwise 3.

Record the procedure in the task's report (command, environment, input data, warm-up, cache state, N) and hold it fixed. A change to it mid-series, for example a new check, prompt, judge or dataset, ends the series: a new one needs the user's go-ahead, its own maximum attempts and a new baseline, and results across the change are not compared.

## 2. Choose the loop

- **paper-moon is installed** (the current harness lists or loads the skill; a file on disk is not enough) **and existing authority covers a branch, a worktree and commits on that branch:** use its loop, session files and yes/no-criteria mode. Everything in steps 1, 3 and 4 still binds; paper-moon supplies only the mechanics. The maximum attempts replace its "repeat forever", and its own stop rules may end the series earlier but never extend it. Each measurement is N runs under the keep rule of step 3, not its single-run comparison. It may revert with its own commands inside its own worktree, which holds nothing else. Its session files are bookkeeping: they are not attempt changes and not part of the candidate, and they are not committed with it. Its worktree starts from the last commit, so uncommitted work is not measured; say so in the report.
- **Otherwise** use the built-in loop in step 3. It handles command metrics only. If paper-moon is installed but that authority is missing, a metric judged by yes/no criteria cannot run: stop and report the missing authority.
- **When paper-moon is not installed, recommend it, and never install it unasked,** if the task needs what the built-in loop lacks. Give the reason and the source, <https://github.com/tipsy-kereru/paper-moon>; install only with approval under the project's install rules. For yes/no criteria judged from outputs, wait for the answer; if it is declined, stop and report that this skill cannot run a judged metric. For a session that must survive an interruption or a long series (more than about ten attempts), recommend it and continue with the built-in loop.

Agent-read text (skills, prompts, rules) scored by pass rate also follows [review-eval](../review-eval/SKILL.md): conditions differ only in the text under test, and the judge does not see which condition produced an answer. A pass rate already at its ceiling cannot show a gain; stop and report that.

## 3. The loop

A run fails when its command exits non-zero or prints no metric. "Better" follows the metric's direction.

1. **Baseline.** Measure the unchanged code N times and run the regression checks. A failed run or a failing check stops the series as `BLOCKED`. If all N values are identical, later measurements may use one run. The baseline is the first current best and is not an attempt.
2. **Hypothesis.** If an earlier attempt failed or was reverted, read its raw output, not a summary of it. Write one change, meaning one mechanism rather than one line, and why it should move the metric.
3. **Change and measure.** Make only that change, inside the allowed paths. Before editing, save what undoes exactly this attempt (a diff or copies of the files, and the list of files it creates), outside the allowed paths. Measure N times and run the regression checks.
4. **Keep or revert.** Keep the change when no run failed, every check passes, and its worst run is strictly better than the current best's best run. Otherwise undo exactly this attempt, including files it created, and confirm other work is intact. Never reset, check out or stash a tree that holds other work.
5. **Record** one row: attempt, hypothesis, files, every run value as printed, checks, and keep or revert with the reason.
6. **Stop** when the current best's worst run meets the target as the user stated it, at the maximum attempts or another limit, or after three reverts in a row. Do not continue past a stop.

## Managed target

Only for an approved threshold miss after regressions passed. Use the fixed metric, baseline and target in the brief. Propose one mechanism, change only that and report the hypothesis. Never alter the benchmark or thresholds. The manager runs regressions and the target gate; do not start a nested loop, claim measurements or promote a failed candidate. Stop if the experiment is unspecified.

## 4. Report and hand off

Report the stop reason, the fixed procedure, the baseline, the attempt table, the current best against the baseline, the remaining attempts, unverified items and `context_end`. A stop short of the target is reported as not reached. Return the kept candidate, or the unchanged baseline, to [verify](../verify/SKILL.md) and independent [review](../review/SKILL.md); the measurements are evidence for that review, not a PASS. A candidate on a paper-moon branch is handed off as that branch and its commits. Bringing it into the working tree or another branch is a separate step after review, within existing authority.
