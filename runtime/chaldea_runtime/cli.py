"""Command-line interface for the optional Chaldea unattended run manager."""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import uuid
from typing import Any, List, Optional, Sequence

from .adapters.agy import AgyAdapter
from .adapters.claude import ClaudeAdapter
from .adapters.codex import CodexAdapter
from .adapters.policy_parser import PolicyParseError, parse_harness_policy
from .adapters.preflight import (
    probe_agy_capabilities,
    probe_claude_capabilities,
    probe_codex_capabilities,
)
from .decisions import build_decision_summary, format_decision_table
from .disk_gate import snapshot_worktree
from .models import TaskSpec
from .orca_bridge import attach_orca, detach_orca, observe_run_snapshot
from .store import StateStore, default_state_dir, resolve_git_common_root
from .supervisor import RuntimePolicy, UnattendedSupervisor
from .trace_export import write_runtime_trace


def _load_task_specs(spec_path: Path) -> List[TaskSpec]:
    data = json.loads(spec_path.read_text(encoding="utf-8"))
    raw_tasks = data.get("tasks") if isinstance(data, dict) else data
    if not isinstance(raw_tasks, list) or not raw_tasks:
        raise ValueError("Task spec JSON must contain a non-empty 'tasks' list")
    specs: List[TaskSpec] = []
    for idx, item in enumerate(raw_tasks, start=1):
        specs.append(
            TaskSpec(
                task_id=int(item.get("task_id", idx)),
                title=str(item["title"]),
                spec=str(item["spec"]),
                allowed_paths=[str(p) for p in item.get("allowed_paths", [])],
                dod_commands=[[str(arg) for arg in cmd] for cmd in item.get("dod_commands", [])],
                depends_on=[int(d) for d in item.get("depends_on", [])],
            )
        )
    return specs


def _load_baseline_policy(
    agents_md: Path,
    worktree: Path,
    base_rev: str,
    worker_tier: str,
) -> RuntimePolicy:
    """Read baseline `AGENTS.md` (R1-08 / `skills/harness/SKILL.md:35`).

    If `agents_md` lies inside `worktree`, refuses dirty/tampered worktree `AGENTS.md` and
    parses the committed baseline from `base_rev`'s head SHA.
    """
    wt_resolved = worktree.resolve()
    am_resolved = agents_md.resolve()
    try:
        rel = am_resolved.relative_to(wt_resolved).as_posix()
        inside_wt = True
    except ValueError:
        rel = ""
        inside_wt = False

    if not inside_wt:
        return parse_harness_policy(am_resolved, worker_tier=worker_tier)

    base_head = base_rev.split(":", 1)[0]
    st_proc = subprocess.run(
        ["git", "status", "--porcelain", "--", rel],
        cwd=str(wt_resolved),
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        shell=False,
        check=False,
    )
    if st_proc.returncode != 0:
        raise PolicyParseError(f"Failed to verify baseline status of {rel}: {st_proc.stderr}")
    if st_proc.stdout.strip():
        raise PolicyParseError(
            f"Refusing to read dirty worktree policy file {rel}; commit/restore baseline AGENTS.md first"
        )
    show_proc = subprocess.run(
        ["git", "show", f"{base_head}:{rel}"],
        cwd=str(wt_resolved),
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        shell=False,
        check=False,
    )
    if show_proc.returncode != 0:
        raise PolicyParseError(f"Could not read baseline {base_head}:{rel}: {show_proc.stderr}")
    with tempfile.NamedTemporaryFile("w", encoding="utf-8", suffix=".md", delete=False) as tf:
        tf.write(show_proc.stdout)
        tmp_path = Path(tf.name)
    try:
        return parse_harness_policy(tmp_path, worker_tier=worker_tier)
    finally:
        try:
            tmp_path.unlink()
        except OSError:
            pass


def _print_json(data: Any) -> None:
    print(json.dumps(data, indent=2, ensure_ascii=False))


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="chaldea-runtime",
        description="Optional single-host unattended run manager for Chaldea (Issue #9 / D032)",
    )
    parser.add_argument(
        "--state-dir",
        type=Path,
        default=None,
        help="External state directory (must reside outside the repository/worktree)",
    )
    sub = parser.add_subparsers(dest="command", required=True)

    p_start = sub.add_parser("start", help="Persist an approved run and return its run_id")
    p_start.add_argument("--worktree", type=Path, required=True)
    p_start.add_argument("--repo-root", type=Path, default=None)
    p_start.add_argument("--spec", type=Path, required=True, help="JSON file defining approved tasks")
    p_start.add_argument("--run-id", type=str, default=None)
    p_start.add_argument("--budget-turns", type=int, default=6)
    p_start.add_argument("--budget-usd", type=float, default=5.0)
    p_start.add_argument("--owner-id", type=str, default=None)

    p_pre = sub.add_parser("preflight", help="Check installed harness unattended permission capabilities")
    p_pre.add_argument("--worktree", type=Path, required=True)
    p_pre.add_argument("--harness", choices=("claude", "codex", "agy", "all"), default="all")
    p_pre.add_argument("--role", choices=("worker", "reviewer"), default="worker")
    p_pre.add_argument("--check-auth", action="store_true")

    p_status = sub.add_parser("status", help="Show run progress, active worker, waiting reason, and decisions")
    p_status.add_argument("--run-id", type=str, required=True)
    p_status.add_argument("--no-orca-probe", action="store_true")
    p_status.add_argument("--json", action="store_true", dest="as_json")

    p_decs = sub.add_parser("decisions", help="Show consolidated pending human decisions")
    p_decs.add_argument("--run-id", type=str, required=True)
    p_decs.add_argument("--json", action="store_true", dest="as_json")

    p_decide = sub.add_parser("decide", help="Approve or reject a pending decision gate")
    p_decide.add_argument("--run-id", type=str, required=True)
    p_decide.add_argument("--task-id", type=int, required=True)
    grp = p_decide.add_mutually_exclusive_group(required=True)
    grp.add_argument("--approve", action="store_true")
    grp.add_argument("--reject", action="store_true")
    p_decide.add_argument("--note", type=str, default="")

    p_cancel = sub.add_parser("cancel", help="Cancel a run (prevents any new turns)")
    p_cancel.add_argument("--run-id", type=str, required=True)

    p_resume = sub.add_parser("resume", help="Re-acquire lease, reconcile unknown actions, and advance run")
    p_resume.add_argument("--run-id", type=str, required=True)
    p_resume.add_argument("--agents-md", type=Path, required=True, help="Baseline AGENTS.md with chaldea-harness policy")
    p_resume.add_argument("--worker-tier", choices=("light", "standard", "hard"), default="standard")
    p_resume.add_argument("--owner-id", type=str, default=None)
    p_resume.add_argument("--max-steps", type=int, default=20)
    p_resume.add_argument("--stability-seconds", type=float, default=5.0)
    p_resume.add_argument("--check-auth", action="store_true")

    p_trace = sub.add_parser("export-trace", help="Export run trace JSON for Lean chaldea-trace --runtime-single")
    p_trace.add_argument("--run-id", type=str, required=True)
    p_trace.add_argument("--output", type=Path, required=True)

    p_oa = sub.add_parser("orca-attach", help="Attach read-only Orca observation to a run")
    p_oa.add_argument("--run-id", type=str, required=True)

    p_od = sub.add_parser("orca-detach", help="Detach Orca observation without cancelling the run")
    p_od.add_argument("--run-id", type=str, required=True)

    return parser


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    state_dir = args.state_dir or default_state_dir()

    if args.command == "preflight":
        results = []
        if args.harness in ("claude", "all"):
            r = probe_claude_capabilities(args.role, args.worktree, check_auth=args.check_auth)
            results.append(r.__dict__)
        if args.harness in ("codex", "all"):
            r = probe_codex_capabilities(args.role, args.worktree, check_auth=args.check_auth)
            results.append(r.__dict__)
        if args.harness == "agy" or (args.harness == "all" and shutil.which("agy")):
            r = probe_agy_capabilities(args.role, args.worktree, check_auth=args.check_auth)
            results.append(r.__dict__)
        _print_json({"preflight": results})
        return 0 if all(item["ok"] for item in results) else 1

    if args.command == "start":
        worktree = args.worktree.resolve()
        common_root = resolve_git_common_root(worktree)
        repo_root = (args.repo_root or common_root or worktree).resolve()
        forbidden = [repo_root, worktree]
        if common_root is not None:
            forbidden.append(common_root)
        store = StateStore(state_dir, forbidden_roots=forbidden)
        specs = _load_task_specs(args.spec)
        snap = snapshot_worktree(worktree)
        if not snap.git_ok:
            raise RuntimeError(f"Worktree is not a valid git checkout: {worktree}")
        run_id = args.run_id or f"run-{uuid.uuid4().hex[:12]}"
        owner_id = args.owner_id or f"pid-{os.getpid()}"
        run = store.create_run(
            run_id=run_id,
            repo_root=repo_root,
            worktree_path=worktree,
            base_rev=snap.rev_id,
            tasks=specs,
            budget_max_turns=args.budget_turns,
            budget_max_usd=args.budget_usd,
            owner_id=owner_id,
        )
        _print_json(
            {
                "run_id": run.run_id,
                "owner_epoch": run.owner_epoch,
                "base_rev": run.base_rev,
                "state_dir": str(store.state_dir),
                "task_count": len(specs),
            }
        )
        return 0

    # R1-08: Never create an empty DB on non-start commands; always re-verify run isolation!
    store = StateStore(state_dir, create_if_missing=False)
    run_meta = store.validate_run_isolation(args.run_id)

    if args.command == "status":
        snap = observe_run_snapshot(store, args.run_id, probe_orca=not args.no_orca_probe)
        if args.as_json:
            _print_json(snap)
        else:
            print(
                f"Run {snap['run_id']}: status={snap['status']} epoch={snap['owner_epoch']} "
                f"turns={snap['turns_used']}/{snap['budget_max_turns']} "
                f"waiting={snap['waiting_reason']}"
            )
            for t in snap["tasks"]:
                print(f"  task {t['task_id']} ({t['title']}): {t['status']} round={t['review_round']}")
            if snap["open_decisions"]:
                print(format_decision_table(build_decision_summary(store, args.run_id)))
        return 0

    if args.command == "decisions":
        summary = build_decision_summary(store, args.run_id)
        if args.as_json:
            _print_json(summary)
        else:
            print(format_decision_table(summary))
        return 0

    if args.command == "decide":
        dec = store.resolve_decision(
            args.run_id,
            args.task_id,
            approved=bool(args.approve),
            note=args.note,
        )
        _print_json(
            {
                "decision_id": dec.decision_id,
                "task_id": dec.task_id,
                "status": dec.status,
                "note": dec.resolution_note,
            }
        )
        return 0

    if args.command == "cancel":
        run = store.cancel_run(args.run_id)
        _print_json({"run_id": run.run_id, "status": run.status.value})
        return 0

    if args.command == "export-trace":
        out = write_runtime_trace(store, args.run_id, args.output)
        _print_json({"run_id": args.run_id, "trace_path": str(out)})
        return 0

    if args.command == "orca-attach":
        _print_json(attach_orca(store, args.run_id))
        return 0

    if args.command == "orca-detach":
        _print_json(detach_orca(store, args.run_id))
        return 0

    if args.command == "resume":
        policy = _load_baseline_policy(
            args.agents_md,
            Path(run_meta.worktree_path),
            run_meta.base_rev,
            args.worker_tier,
        )
        adapters = {
            "claude": ClaudeAdapter(approval=policy.approval, check_auth=args.check_auth),
            "codex": CodexAdapter(check_auth=args.check_auth),
            "agy": AgyAdapter(approval=policy.approval, check_auth=args.check_auth),
        }
        sup = UnattendedSupervisor(
            store,
            adapters,
            policy,
            stability_interval_seconds=args.stability_seconds,
        )
        owner_id = args.owner_id or f"pid-{os.getpid()}"
        rec = sup.resume_and_reconcile(args.run_id, owner_id)
        steps = sup.run_until_idle(args.run_id, rec.epoch, max_steps=args.max_steps)
        _print_json(
            {
                "run_id": args.run_id,
                "epoch": rec.epoch,
                "reconcile_notes": rec.notes,
                "steps": [
                    {
                        "status": s.run_status,
                        "progressed": s.progressed,
                        "notes": s.notes,
                    }
                    for s in steps
                ],
                "final_snapshot": observe_run_snapshot(store, args.run_id, probe_orca=False),
            }
        )
        return 0

    return 2


if __name__ == "__main__":
    sys.exit(main())
