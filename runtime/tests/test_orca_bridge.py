"""Unit tests for Orca read-only observer bridge (D031 / R1-09) and hardened CLI (R1-08)."""

from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

RUNTIME_DIR = Path(__file__).resolve().parents[1]
if str(RUNTIME_DIR) not in sys.path:
    sys.path.insert(0, str(RUNTIME_DIR))

from chaldea_runtime.adapters.policy_parser import PolicyParseError  # noqa: E402
from chaldea_runtime.cli import _load_baseline_policy  # noqa: E402
from chaldea_runtime.models import ActionKind, DeliveryOutcome, RunStatus, TaskSpec  # noqa: E402
from chaldea_runtime.orca_bridge import (  # noqa: E402
    attach_orca,
    detach_orca,
    observe_run_snapshot,
    probe_orca_readiness,
    resolve_orca_binary,
)
from chaldea_runtime.store import StateStore  # noqa: E402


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


class OrcaBridgeAndCliTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.repo = self.root / "repo"
        self.repo.mkdir()
        _git(self.repo, "init")
        _git(self.repo, "config", "user.email", "t@example.com")
        _git(self.repo, "config", "user.name", "T")
        (self.repo / "a.py").write_text("x = 1\n", encoding="utf-8")
        (self.repo / "AGENTS.md").write_text(
            "<!-- chaldea-harness:start -->\n"
            "- coordinator: codex · gpt-5 · high\n"
            "- worker light: claude · haiku · low\n"
            "- worker standard: claude · sonnet · medium\n"
            "- worker hard: claude · opus · high\n"
            "- reviewer: codex · gpt-5 · high\n"
            "- approval: auto\n"
            "<!-- chaldea-harness:end -->\n",
            encoding="utf-8",
        )
        _git(self.repo, "add", ".")
        _git(self.repo, "commit", "-m", "init")
        self.base_head = _git(self.repo, "rev-parse", "HEAD")
        self.state_dir = self.root / "ext-state"

    def test_d031_orca_binary_resolution_and_no_silent_dev_fallthrough(self) -> None:
        which_map = {"orca": "/usr/bin/orca", "orca-ide": "/usr/local/bin/orca-ide", "orca-dev": "/dev/orca-dev"}
        self.assertEqual(
            resolve_orca_binary(env={}, platform_name="linux", which_fn=which_map.get, exists_fn=lambda _: False),
            "/usr/local/bin/orca-ide",
        )
        self.assertIsNone(
            resolve_orca_binary(
                env={},
                platform_name="linux",
                which_fn=lambda n: "/usr/bin/orca" if n == "orca" else None,
                exists_fn=lambda _: False,
            )
        )
        self.assertEqual(
            resolve_orca_binary(
                env={"ORCA_DEV_REPO_ROOT": "/src/orca"},
                platform_name="darwin",
                which_fn=which_map.get,
                exists_fn=lambda _: False,
            ),
            "/dev/orca-dev",
        )
        # R1-09: ORCA_DEV_REPO_ROOT set with missing `orca-dev` must NOT silently fall through to `orca`!
        self.assertIsNone(
            resolve_orca_binary(
                env={"ORCA_DEV_REPO_ROOT": "/src/orca"},
                platform_name="darwin",
                which_fn=lambda n: "/usr/bin/orca" if n == "orca" else None,
                exists_fn=lambda _: False,
            )
        )
        self.assertEqual(
            resolve_orca_binary(
                env={"ORCA_CLI_COMMAND": "/custom/orca"},
                platform_name="darwin",
                which_fn=which_map.get,
                exists_fn=lambda p: p == "/custom/orca",
            ),
            "/custom/orca",
        )

    def test_r1_08_baseline_policy_refuses_dirty_worktree_agents_md(self) -> None:
        pol = _load_baseline_policy(
            self.repo / "AGENTS.md", self.repo, f"{self.base_head}:0000", "standard"
        )
        self.assertEqual(pol.worker.harness, "claude")

        # Tampering AGENTS.md in working tree must fail closed!
        (self.repo / "AGENTS.md").write_text("tampered\n", encoding="utf-8")
        with self.assertRaises(PolicyParseError):
            _load_baseline_policy(
                self.repo / "AGENTS.md", self.repo, f"{self.base_head}:0000", "standard"
            )

    def test_orca_probe_and_detach_never_cancels_run(self) -> None:
        store = StateStore(self.state_dir, forbidden_roots=(self.repo,))
        store.create_run(
            run_id="run-orca",
            repo_root=self.repo,
            worktree_path=self.repo,
            base_rev="head1",
            tasks=[TaskSpec(1, "Task 1", "spec", ["a.py"], [])],
            budget_max_turns=3,
            budget_max_usd=1.0,
            owner_id="mgr-1",
        )
        self.assertFalse(probe_orca_readiness(binary="").ready)

        def fake_status(cmd):
            return subprocess.CompletedProcess(
                cmd,
                0,
                stdout=json.dumps(
                    {
                        "result": {
                            "app": {"running": True},
                            "runtime": {"reachable": True, "state": "ready"},
                        }
                    }
                ),
                stderr="",
            )

        ready = probe_orca_readiness(binary="/bin/orca", runner=fake_status)
        self.assertTrue(ready.ready)

        attach_orca(store, "run-orca")
        self.assertTrue(store.get_run("run-orca").orca_attached)
        snap = detach_orca(store, "run-orca")
        self.assertEqual(snap["status"], RunStatus.ACTIVE.value)
        self.assertFalse(store.get_run("run-orca").orca_attached)

        act = store.schedule_action("run-orca", 1, 1, ActionKind.WORKER_TURN)
        assert act is not None
        _, att = store.dispatch_action("run-orca", 1, act.action_id, "worker", "claude", "s", "m")
        store.reconcile_action("run-orca", 1, act.action_id, True)
        store.receive_delivery_and_schedule(
            "run-orca",
            1,
            delivery_id=1,
            task_id=1,
            outcome=DeliveryOutcome.PERMISSION_DENIED,
            attempt_id=att.attempt_id,
            permission_request={"role": "worker", "requested_permission": "net", "target": "api", "reason": "blocked"},
        )
        obs = observe_run_snapshot(store, "run-orca", orca_readiness=ready)
        self.assertEqual(len(obs["open_decisions"]), 1)
        self.assertIn("waiting_human_decisions", obs["waiting_reason"])

    def test_cli_start_status_cancel_export_and_readonly_no_create(self) -> None:
        spec_file = self.root / "spec.json"
        spec_file.write_text(
            json.dumps(
                {
                    "tasks": [
                        {
                            "task_id": 1,
                            "title": "Fix a.py",
                            "spec": "Update a.py",
                            "allowed_paths": ["a.py"],
                            "dod_commands": [[sys.executable, "-c", "print('ok')"]],
                        }
                    ]
                }
            ),
            encoding="utf-8",
        )
        env = dict(os.environ)
        env["PYTHONPATH"] = str(RUNTIME_DIR)

        def run_cli(sdir: Path, *args: str) -> subprocess.CompletedProcess:
            return subprocess.run(
                [sys.executable, "-m", "chaldea_runtime", "--state-dir", str(sdir), *args],
                env=env,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                check=False,
            )

        # R1-08: `status` on an empty repo dir MUST fail without creating a DB inside the repo!
        p_bad = run_cli(self.repo / "no-db-here", "status", "--run-id", "cli-1", "--no-orca-probe")
        self.assertNotEqual(p_bad.returncode, 0)
        self.assertFalse((self.repo / "no-db-here").exists())

        p1 = run_cli(
            self.state_dir, "start", "--worktree", str(self.repo), "--spec", str(spec_file), "--run-id", "cli-1"
        )
        self.assertEqual(p1.returncode, 0, p1.stderr)
        p2 = run_cli(self.state_dir, "status", "--run-id", "cli-1", "--no-orca-probe", "--json")
        self.assertEqual(p2.returncode, 0, p2.stderr)
        self.assertEqual(json.loads(p2.stdout)["status"], "active")
        p3 = run_cli(self.state_dir, "cancel", "--run-id", "cli-1")
        self.assertEqual(p3.returncode, 0, p3.stderr)
        self.assertEqual(json.loads(p3.stdout)["status"], "cancelled")
        trace_out = self.root / "cli-trace.json"
        p4 = run_cli(self.state_dir, "export-trace", "--run-id", "cli-1", "--output", str(trace_out))
        self.assertEqual(p4.returncode, 0, p4.stderr)
        self.assertTrue(trace_out.is_file())


if __name__ == "__main__":
    unittest.main()
