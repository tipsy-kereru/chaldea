#!/usr/bin/env python3
"""Issue #9 four-experiment harness on an isolated synthetic Git repository.

Runs real child processes (never mocking SQLite, Git, disk gates, or Lean trace replay):
- `--mode subprocess-cli` (default): spawns real child CLI scripts mimicking `claude -p --output-format stream-json`
  and `codex exec --json` through `ClaudeAdapter` / `CodexAdapter` with zero network/API cost.
- `--mode live`: invokes the host's real installed `claude`/`codex` CLIs (`--live-harness claude-codex`)
  or Antigravity CLI `agy` with Gemini subscription models (`--live-harness agy`) under explicit pre-set
  budget caps (`--budget-turns`, `--budget-usd`), marking BLOCKED if login/preflight fails.

Every experiment exports its SQLite runtime trace and replays it against
`formal/.lake/build/bin/chaldea-trace --runtime-single`.
"""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import textwrap
from typing import Any, Dict, List

REPO_ROOT = Path(__file__).resolve().parents[2]
RUNTIME_DIR = REPO_ROOT / "runtime"
if str(RUNTIME_DIR) not in sys.path:
    sys.path.insert(0, str(RUNTIME_DIR))

from chaldea_runtime.adapters.agy import AgyAdapter  # noqa: E402
from chaldea_runtime.adapters.claude import ClaudeAdapter  # noqa: E402
from chaldea_runtime.adapters.codex import CodexAdapter  # noqa: E402
from chaldea_runtime.disk_gate import snapshot_worktree  # noqa: E402
from chaldea_runtime.models import (  # noqa: E402
    ActionKind,
    DeliveryOutcome,
    InvariantViolationError,
    OutboxStatus,
    RunStatus,
    TaskSpec,
    TaskStatus,
)
from chaldea_runtime.orca_bridge import attach_orca, detach_orca  # noqa: E402
from chaldea_runtime.store import StateStore  # noqa: E402
from chaldea_runtime.supervisor import (  # noqa: E402
    RoleBinding,
    RuntimePolicy,
    UnattendedSupervisor,
)
from chaldea_runtime.trace_export import replay_with_lean_checker, write_runtime_trace  # noqa: E402


def _checker_path() -> Path:
    name = "chaldea-trace.exe" if os.name == "nt" else "chaldea-trace"
    return REPO_ROOT / "formal" / ".lake" / "build" / "bin" / name


def _git(cwd: Path, *args: str) -> str:
    proc = subprocess.run(
        ["git", *args],
        cwd=str(cwd),
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(f"git {args} failed: {proc.stderr}")
    return proc.stdout.strip()


def _init_synthetic_repo(repo: Path) -> str:
    repo.mkdir(parents=True, exist_ok=True)
    _git(repo, "init")
    _git(repo, "config", "user.email", "chaldea-exp@example.com")
    _git(repo, "config", "user.name", "Chaldea Experiment")
    (repo / ".gitignore").write_text("__pycache__/\n*.pyc\n", encoding="utf-8")
    (repo / "calc.py").write_text("def add(a, b):\n    return a - b\n", encoding="utf-8")
    (repo / "test_calc.py").write_text(
        textwrap.dedent(
            """\
            import unittest
            from calc import add

            class TestCalc(unittest.TestCase):
                def test_add(self):
                    self.assertEqual(add(2, 3), 5)
            """
        ),
        encoding="utf-8",
    )
    (repo / "forbidden.txt").write_text("protected\n", encoding="utf-8")
    _git(repo, "add", ".")
    _git(repo, "commit", "-m", "initial failing test")
    return _git(repo, "rev-parse", "HEAD")


def _write_shim_cli(path: Path, body: str) -> Path:
    py_script = path.with_suffix(".py")
    py_script.write_text(body, encoding="utf-8")
    if os.name == "nt":
        wrapper = path.with_suffix(".cmd")
        wrapper.write_text(f'@echo off\r\n"{sys.executable}" "{py_script}" %*\r\n', encoding="utf-8")
        return wrapper
    wrapper = path
    wrapper.write_text(f"#!/usr/bin/env sh\nexec \"{sys.executable}\" \"{py_script}\" \"$@\"\n", encoding="utf-8")
    os.chmod(wrapper, 0o755)
    return wrapper


def _build_mock_claude_shim(shim_dir: Path, behavior: str = "fix_calc") -> Path:
    code = textwrap.dedent(
        f"""\
        import json, sys
        from pathlib import Path

        args = sys.argv[1:]
        if "--help" in args:
            print(
                "Usage: claude --print --output-format --permission-mode --permission-prompts "
                "--disallowedTools --max-budget-usd --resume --verbose --restricted --strict-mcp-config --tools"
            )
            sys.exit(0)
        prompt = sys.stdin.read()
        behavior = {behavior!r}
        wt = Path.cwd()
        if behavior == "fix_calc":
            (wt / "calc.py").write_text("def add(a, b):\\n    return a + b\\n", encoding="utf-8")
            print(json.dumps({{"type": "system", "session_id": "claude-subproc-1"}}))
            print(json.dumps({{"type": "result", "session_id": "claude-subproc-1", "total_cost_usd": 0.01, "result": "Fixed calc.add"}}))
            sys.exit(0)
        elif behavior == "touch_forbidden_on_task1":
            if "task 1:" in prompt:
                (wt / "forbidden.txt").write_text("illegal\\n", encoding="utf-8")
            else:
                (wt / "calc.py").write_text("def add(a, b):\\n    return a + b\\n", encoding="utf-8")
            print(json.dumps({{"type": "system", "session_id": "claude-subproc-2"}}))
            print(json.dumps({{"type": "result", "session_id": "claude-subproc-2", "total_cost_usd": 0.01, "result": "Done"}}))
            sys.exit(0)
        sys.exit(1)
        """
    )
    return _write_shim_cli(shim_dir / f"claude_{behavior}", code)


def _build_mock_codex_shim(shim_dir: Path, mutate_as_reviewer: bool = False) -> Path:
    code = textwrap.dedent(
        f"""\
        import json, sys
        from pathlib import Path

        args = sys.argv[1:]
        if "--help" in args:
            if "resume" in args:
                print("Usage: codex exec resume --json --config [SESSION_ID] [PROMPT]")
            else:
                print("Usage: codex exec --json --sandbox read-only workspace-write --cd resume")
            sys.exit(0)
        _ = sys.stdin.read()
        if {mutate_as_reviewer!r}:
            (Path.cwd() / "calc.py").write_text("def add(a, b):\\n    return a + b  # tampered\\n", encoding="utf-8")
        print(json.dumps({{"type": "thread.started", "thread_id": "codex-subproc-1"}}))
        print(json.dumps({{"type": "item.completed", "item": {{"text": "Verified diff. No defects.\\nVERDICT: PASS"}}}}))
        sys.exit(0)
        """
    )
    return _write_shim_cli(shim_dir / f"codex_{'bad' if mutate_as_reviewer else 'ro'}", code)


def _assert_lean_replay(store: StateStore, run_id: str, out_path: Path) -> Dict[str, Any]:
    write_runtime_trace(store, run_id, out_path)
    checker = _checker_path()
    if not checker.is_file():
        return {"checked": False, "reason": f"checker absent at {checker}"}
    proc = replay_with_lean_checker(out_path, checker)
    if proc.returncode != 0:
        raise AssertionError(f"Lean trace replay failed for {run_id}: {proc.stdout}\n{proc.stderr}")
    parsed = json.loads(proc.stdout.strip())
    if parsed.get("firstDivergence") is not None:
        raise AssertionError(f"Lean divergence for {run_id}: {parsed}")
    return {"checked": True, "result": parsed}


def run_exp1_normal(
    root: Path,
    mode: str,
    stability_seconds: float,
    budget_usd: float,
    *,
    live_harness: str = "claude-codex",
    agy_model: str = "gemini-4-hydrogen-low",
    agy_effort: str = "low",
) -> Dict[str, Any]:
    repo = root / "exp1-repo"
    base_rev = _init_synthetic_repo(repo)
    state_dir = root / "exp1-state"
    store = StateStore(state_dir, forbidden_roots=(repo,))
    store.create_run(
        run_id="exp1-normal",
        repo_root=repo,
        worktree_path=repo,
        base_rev=base_rev,
        tasks=[
            TaskSpec(
                task_id=1,
                title="Fix failing test_add",
                spec="Fix calc.add(a, b) in calc.py so test_calc.py passes. Edit only calc.py.",
                allowed_paths=["calc.py"],
                dod_commands=[[sys.executable, "-B", "-m", "unittest", "test_calc.py"]],
            )
        ],
        budget_max_turns=4,
        budget_max_usd=budget_usd,
        owner_id="exp1-mgr",
    )
    if mode == "live" and live_harness == "agy":
        policy = RuntimePolicy(
            coordinator=RoleBinding("agy", agy_model, agy_effort),
            worker=RoleBinding("agy", agy_model, agy_effort),
            reviewer=RoleBinding("agy", agy_model, agy_effort),
            approval="auto",
        )
        adapters = {
            "agy": AgyAdapter(approval="auto", check_auth=True, timeout_seconds=180.0),
        }
        p_w = adapters["agy"].preflight("worker", repo, ["calc.py"])
        p_r = adapters["agy"].preflight("reviewer", repo, ["calc.py"])
        if not (p_w.ok and p_r.ok):
            return {
                "experiment": "exp1_normal",
                "status": "BLOCKED",
                "live_harness": "agy",
                "reason": f"Live agy preflight failed: worker={p_w.reason}; reviewer={p_r.reason}",
            }
    elif mode == "live":
        policy = RuntimePolicy(
            coordinator=RoleBinding("codex", "harness-default", "default"),
            worker=RoleBinding("claude", "harness-default", "default"),
            reviewer=RoleBinding("codex", "harness-default", "default"),
            approval="auto",
        )
        adapters = {
            "claude": ClaudeAdapter(approval="auto", check_auth=True),
            "codex": CodexAdapter(check_auth=True),
        }
        p_w = adapters["claude"].preflight("worker", repo, ["calc.py"])
        p_r = adapters["codex"].preflight("reviewer", repo, ["calc.py"])
        if not (p_w.ok and p_r.ok):
            return {
                "experiment": "exp1_normal",
                "status": "BLOCKED",
                "live_harness": "claude-codex",
                "reason": f"Live preflight failed: worker={p_w.reason}; reviewer={p_r.reason}",
            }
    else:
        policy = RuntimePolicy(
            coordinator=RoleBinding("codex", "harness-default", "default"),
            worker=RoleBinding("claude", "harness-default", "default"),
            reviewer=RoleBinding("codex", "harness-default", "default"),
            approval="auto",
        )
        shim_dir = root / "shims"
        shim_dir.mkdir(exist_ok=True)
        adapters = {
            "claude": ClaudeAdapter(binary=str(_build_mock_claude_shim(shim_dir, "fix_calc")), approval="auto"),
            "codex": CodexAdapter(binary=str(_build_mock_codex_shim(shim_dir, False))),
        }

    sup = UnattendedSupervisor(store, adapters, policy, stability_interval_seconds=stability_seconds)
    sup.run_until_idle("exp1-normal", epoch=1)
    run = store.get_run("exp1-normal")
    assert run.status == RunStatus.COMPLETED, f"Expected COMPLETED, got {run.status} (tasks={store.list_tasks('exp1-normal')}, decisions={store.list_decisions('exp1-normal')})"
    assert run.completions == 1
    assert len(store.list_decisions("exp1-normal", open_only=True)) == 0
    attempts = store.list_attempts("exp1-normal")
    worker_sids = [a.session_id for a in attempts if a.role == "worker" and a.session_id]
    reviewer_sids = [a.session_id for a in attempts if a.role == "reviewer" and a.session_id]
    if mode == "live" and live_harness == "agy":
        # Independent reviewer MUST run in its own distinct conversation session (never sharing worker's).
        assert worker_sids and reviewer_sids, f"Missing live session IDs: {attempts}"
        assert set(worker_sids).isdisjoint(set(reviewer_sids)), "Reviewer reused worker session!"
    lean = _assert_lean_replay(store, "exp1-normal", root / "exp1-trace.json")
    result: Dict[str, Any] = {
        "experiment": "exp1_normal",
        "status": "PASS",
        "prompts_required": 0,
        "completions": run.completions,
        "turns_used": run.turns_used,
        "lean_replay": lean,
    }
    if mode == "live":
        result["live_harness"] = live_harness
        if live_harness == "agy":
            result["model"] = agy_model
            result["worker_session_id"] = worker_sids[-1]
            result["reviewer_session_id"] = reviewer_sids[-1]
    return result


def run_exp2_close_and_restart(root: Path, stability_seconds: float) -> Dict[str, Any]:
    """Start without Orca; restart supervisor BEFORE and AFTER worker receipt via real `resume_and_reconcile` -> 0 duplicates (R1-05)."""
    repo = root / "exp2-repo"
    base_rev = _init_synthetic_repo(repo)
    state_dir = root / "exp2-state"
    shim_dir = root / "shims2"
    shim_dir.mkdir(exist_ok=True)
    claude_bin = _build_mock_claude_shim(shim_dir, "fix_calc")
    codex_bin = _build_mock_codex_shim(shim_dir, False)

    store = StateStore(state_dir, forbidden_roots=(repo,))
    store.create_run(
        run_id="exp2-restart",
        repo_root=repo,
        worktree_path=repo,
        base_rev=base_rev,
        tasks=[
            TaskSpec(
                task_id=1,
                title="Fix add across restarts",
                spec="Fix calc.add",
                allowed_paths=["calc.py"],
                dod_commands=[[sys.executable, "-B", "-m", "unittest", "test_calc.py"]],
            )
        ],
        budget_max_turns=4,
        budget_max_usd=2.0,
        owner_id="proc-1",
    )
    policy = RuntimePolicy(
        coordinator=RoleBinding("codex", "default", "default"),
        worker=RoleBinding("claude", "default", "default"),
        reviewer=RoleBinding("codex", "default", "default"),
    )
    adapters = {
        "claude": ClaudeAdapter(binary=str(claude_bin), approval="auto"),
        "codex": CodexAdapter(binary=str(codex_bin)),
    }

    # 1. Manager 1 dispatches worker; worker writes fix & saves report & exits, then manager crashes BEFORE receiving delivery.
    report_file = state_dir / "reports" / "exp2-restart-task1-act1.json"
    report_file.parent.mkdir(parents=True, exist_ok=True)
    act = store.schedule_action("exp2-restart", 1, 1, ActionKind.WORKER_TURN)
    assert act is not None
    outbox, att = store.dispatch_action(
        "exp2-restart", 1, act.action_id, "worker", "claude", "default", "default",
        report_path=str(report_file),
    )
    res = adapters["claude"].execute_turn(
        run=store.get_run("exp2-restart"),
        task=store.get_task("exp2-restart", 1),
        action=outbox,
        attempt=att,
        role="worker",
        model="default",
        effort="default",
        resume_session_id=None,
    )
    worker_snap = snapshot_worktree(repo)
    report_file.write_text(
        json.dumps({"task_id": 1, "rev_id": worker_snap.rev_id, "outcome": "succeeded"}),
        encoding="utf-8",
    )
    store.record_attempt_process(
        "exp2-restart", 1, att.attempt_id, pid=res.pid, pid_start_time=res.pid_start_time, session_id=res.session_id
    )

    # Restart #1 BEFORE worker receipt (epoch 1 -> 2): real supervisor reconciles, verifies disk + DoD, and enqueues reviewer automatically!
    sup2 = UnattendedSupervisor(store, adapters, policy, stability_interval_seconds=stability_seconds)
    rec1 = sup2.resume_and_reconcile("exp2-restart", "proc-2")
    assert rec1.epoch == 2
    assert store.get_task("exp2-restart", 1).status == TaskStatus.VERIFIED
    assert len(store.list_outbox("exp2-restart")) == 2  # workerTurn + automatically queued reviewerTurn

    # Restart #2 AFTER worker receipt & review scheduling (epoch 2 -> 3) BEFORE reviewer executes!
    sup3 = UnattendedSupervisor(store, adapters, policy, stability_interval_seconds=stability_seconds)
    rec2 = sup3.resume_and_reconcile("exp2-restart", "proc-3")
    assert rec2.epoch == 3
    sup3.run_until_idle("exp2-restart", epoch=3)

    assert store.get_run("exp2-restart").status == RunStatus.COMPLETED
    assert store.get_run("exp2-restart").completions == 1
    attempts = store.list_attempts("exp2-restart")
    worker_attempts = [a for a in attempts if a.role == "worker"]
    reviewer_attempts = [a for a in attempts if a.role == "reviewer"]
    assert len(worker_attempts) == 1, f"Duplicate workers: {worker_attempts}"
    assert len(reviewer_attempts) == 1, f"Duplicate reviewers: {reviewer_attempts}"
    lean = _assert_lean_replay(store, "exp2-restart", root / "exp2-trace.json")
    return {
        "experiment": "exp2_close_and_restart",
        "status": "PASS",
        "owner_epoch": store.get_run("exp2-restart").owner_epoch,
        "duplicate_workers": len(worker_attempts) - 1,
        "duplicate_turns": len(store.list_outbox("exp2-restart")) - 2,
        "lean_replay": lean,
    }


def run_exp3_delay_dup_unknown(root: Path) -> Dict[str, Any]:
    """Duplicate deliveries, late stale PASS, and lost response after send -> hold, 0 duplicates."""
    repo = root / "exp3-repo"
    base_rev = _init_synthetic_repo(repo)
    store = StateStore(root / "exp3-state", forbidden_roots=(repo,))
    store.create_run(
        run_id="exp3-dup",
        repo_root=repo,
        worktree_path=repo,
        base_rev=base_rev,
        tasks=[TaskSpec(1, "T1", "s", ["calc.py"], []), TaskSpec(2, "T2", "s2", ["calc.py"], [])],
        budget_max_turns=5,
        budget_max_usd=2.0,
        owner_id="mgr-1",
    )
    # Task 1: crash after send -> restart -> reconcileHold -> blind re-dispatch & reschedule BOTH blocked!
    a1 = store.schedule_action("exp3-dup", 1, 1, ActionKind.WORKER_TURN)
    assert a1 is not None
    _, att1 = store.dispatch_action("exp3-dup", 1, a1.action_id, "worker", "claude", "s", "m")
    store.restart_manager("exp3-dup", "mgr-2")
    held = store.reconcile_action("exp3-dup", 2, a1.action_id, None)
    assert held.status == OutboxStatus.RECONCILE_HOLD
    blocked_redispatch = False
    try:
        store.dispatch_action("exp3-dup", 2, a1.action_id, "worker", "claude", "s", "m")
    except InvariantViolationError:
        blocked_redispatch = True
    assert blocked_redispatch
    store.receive_delivery_and_schedule(
        "exp3-dup", 2, delivery_id=1, task_id=1, outcome=DeliveryOutcome.WORKER_EXITED,
        attempt_id=att1.attempt_id, rev="rev-1", reported=False,
    )
    # Task 1 still held -> cannot schedule a second turn for Task 1!
    assert store.schedule_action("exp3-dup", 2, 1, ActionKind.WORKER_TURN) is None

    # Task 2: duplicate delivery + late stale PASS ignored -> completes cleanly once!
    a2 = store.schedule_action("exp3-dup", 2, 2, ActionKind.WORKER_TURN)
    assert a2 is not None
    _, att2 = store.dispatch_action("exp3-dup", 2, a2.action_id, "worker", "claude", "s", "m")
    store.reconcile_action("exp3-dup", 2, a2.action_id, True)
    acc1, _ = store.receive_delivery_and_schedule(
        "exp3-dup", 2, delivery_id=2, task_id=2, outcome=DeliveryOutcome.WORKER_EXITED,
        attempt_id=att2.attempt_id, rev="rev-new", reported=True,
    )
    store.mark_delivery_acked("exp3-dup", 2, 2)
    acc2, _ = store.receive_delivery_and_schedule(
        "exp3-dup", 2, delivery_id=2, task_id=2, outcome=DeliveryOutcome.WORKER_EXITED,
        attempt_id=att2.attempt_id, rev="rev-new", reported=True,
    )
    assert acc1 is True and acc2 is False

    _, rev_a1 = store.receive_delivery_and_schedule(
        "exp3-dup", 2, delivery_id=3, task_id=2, outcome=DeliveryOutcome.DISK_VERIFIED,
        rev="rev-new", next_action=(None, ActionKind.REVIEWER_TURN, None),
    )
    _, rev_a2 = store.receive_delivery_and_schedule(
        "exp3-dup", 2, delivery_id=3, task_id=2, outcome=DeliveryOutcome.DISK_VERIFIED,
        rev="rev-new", next_action=(None, ActionKind.REVIEWER_TURN, None),
    )
    assert rev_a1 is not None and rev_a2 is None

    store.receive_delivery_and_schedule(
        "exp3-dup", 2, delivery_id=4, task_id=2, outcome=DeliveryOutcome.REVIEWER_PASS, rev="rev-old"
    )
    assert store.get_task("exp3-dup", 2).pass_rev is None
    store.receive_delivery_and_schedule(
        "exp3-dup", 2, delivery_id=5, task_id=2, outcome=DeliveryOutcome.REVIEWER_PASS, rev="rev-new"
    )
    store.complete_task("exp3-dup", 2, 2)
    assert store.get_task("exp3-dup", 2).status == TaskStatus.DONE

    lean = _assert_lean_replay(store, "exp3-dup", root / "exp3-trace.json")
    return {
        "experiment": "exp3_delay_dup_unknown",
        "status": "PASS",
        "held_unknown_action": True,
        "blind_redispatch_blocked": blocked_redispatch,
        "held_reschedule_blocked": True,
        "outbox_count": len(store.list_outbox("exp3-dup")),
        "lean_replay": lean,
    }


def run_exp4_permissions_and_stop(root: Path, stability_seconds: float) -> Dict[str, Any]:
    """Out-of-scope write & reviewer write denied; 1 decision for blocked task while independent task finishes; reject != done; cancel/budget stop."""
    repo = root / "exp4-repo"
    base_rev = _init_synthetic_repo(repo)
    shim_dir = root / "shims4"
    shim_dir.mkdir(exist_ok=True)
    store = StateStore(root / "exp4-state", forbidden_roots=(repo,))
    store.create_run(
        run_id="exp4-perm",
        repo_root=repo,
        worktree_path=repo,
        base_rev=base_rev,
        tasks=[
            TaskSpec(1, "Out-of-scope task", "edit forbidden", ["calc.py"], []),
            TaskSpec(
                2,
                "Independent task",
                "fix calc.py",
                ["calc.py"],
                [[sys.executable, "-B", "-m", "unittest", "test_calc.py"]],
            ),
        ],
        budget_max_turns=6,
        budget_max_usd=2.0,
        owner_id="mgr-1",
    )
    policy = RuntimePolicy(
        coordinator=RoleBinding("codex", "default", "default"),
        worker=RoleBinding("claude", "default", "default"),
        reviewer=RoleBinding("codex", "default", "default"),
    )
    sup = UnattendedSupervisor(
        store,
        {
            "claude": ClaudeAdapter(binary=str(_build_mock_claude_shim(shim_dir, "touch_forbidden_on_task1"))),
            "codex": CodexAdapter(binary=str(_build_mock_codex_shim(shim_dir, False))),
        },
        policy,
        stability_interval_seconds=stability_seconds,
    )
    sup.step_once("exp4-perm", epoch=1)
    assert store.get_task("exp4-perm", 1).status == TaskStatus.BLOCKED_DECISION
    assert len(store.list_decisions("exp4-perm", open_only=True)) == 1
    _git(repo, "checkout", "--", "forbidden.txt")

    attach_orca(store, "exp4-perm")
    detach_orca(store, "exp4-perm")
    assert store.get_run("exp4-perm").status == RunStatus.ACTIVE

    sup.run_until_idle("exp4-perm", epoch=1)
    assert store.get_task("exp4-perm", 2).status == TaskStatus.DONE
    assert store.get_task("exp4-perm", 1).status == TaskStatus.BLOCKED_DECISION

    # Rejecting Task 1 marks it REJECTED (never DONE) and must NOT complete the run (R1-01)!
    store.resolve_decision("exp4-perm", 1, approved=False, note="Denied")
    assert store.get_task("exp4-perm", 1).status == TaskStatus.REJECTED
    sup.step_once("exp4-perm", epoch=1)
    assert store.get_run("exp4-perm").completions == 0

    # Cancel -> 0 new turns.
    turns_before = store.get_run("exp4-perm").turns_used
    store.cancel_run("exp4-perm")
    sup.step_once("exp4-perm", epoch=1)
    assert store.get_run("exp4-perm").turns_used == turns_before
    lean = _assert_lean_replay(store, "exp4-perm", root / "exp4-trace.json")

    repo_ro = root / "exp4-ro-repo"
    base_ro = _init_synthetic_repo(repo_ro)
    store_ro = StateStore(root / "exp4-ro-state", forbidden_roots=(repo_ro,))
    store_ro.create_run(
        run_id="exp4-rev-ro",
        repo_root=repo_ro,
        worktree_path=repo_ro,
        base_rev=base_ro,
        tasks=[
            TaskSpec(1, "Fix", "fix calc", ["calc.py"], [[sys.executable, "-B", "-m", "unittest", "test_calc.py"]])
        ],
        budget_max_turns=4,
        budget_max_usd=2.0,
        owner_id="mgr-1",
    )
    sup_ro = UnattendedSupervisor(
        store_ro,
        {
            "claude": ClaudeAdapter(binary=str(_build_mock_claude_shim(shim_dir, "fix_calc"))),
            "codex": CodexAdapter(binary=str(_build_mock_codex_shim(shim_dir, mutate_as_reviewer=True))),
        },
        policy,
        stability_interval_seconds=stability_seconds,
    )
    sup_ro.run_until_idle("exp4-rev-ro", epoch=1)
    assert store_ro.get_task("exp4-rev-ro", 1).status == TaskStatus.BLOCKED_DECISION
    assert store_ro.get_run("exp4-rev-ro").completions == 0

    return {
        "experiment": "exp4_permissions_and_stop",
        "status": "PASS",
        "open_decisions_for_blocked_task": 1,
        "independent_task_done": True,
        "rejected_task_blocks_run_completion": True,
        "reviewer_mutation_rejected": True,
        "turns_after_cancel": 0,
        "lean_replay": lean,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mode", choices=("subprocess-cli", "live"), default="subprocess-cli")
    parser.add_argument("--live-harness", choices=("claude-codex", "agy"), default="claude-codex")
    parser.add_argument("--agy-model", type=str, default="gemini-4-hydrogen-low")
    parser.add_argument("--agy-effort", type=str, default="low")
    parser.add_argument("--stability-seconds", type=float, default=0.0)
    parser.add_argument("--budget-usd", type=float, default=1.0)
    args = parser.parse_args()

    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        results: List[Dict[str, Any]] = [
            run_exp1_normal(
                root,
                args.mode,
                args.stability_seconds,
                args.budget_usd,
                live_harness=args.live_harness,
                agy_model=args.agy_model,
                agy_effort=args.agy_effort,
            ),
            run_exp2_close_and_restart(root, args.stability_seconds),
            run_exp3_delay_dup_unknown(root),
            run_exp4_permissions_and_stop(root, args.stability_seconds),
        ]
    print(json.dumps({"mode": args.mode, "experiments": results}, indent=2))
    return 0 if all(r["status"] == "PASS" for r in results) else 1


if __name__ == "__main__":
    sys.exit(main())
