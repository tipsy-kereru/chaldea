"""Unit tests for single-target PID liveness, start-marker reuse detection, and safe termination (R1-09)."""

from __future__ import annotations

from pathlib import Path
import subprocess
import sys
import unittest

RUNTIME_DIR = Path(__file__).resolve().parents[1]
if str(RUNTIME_DIR) not in sys.path:
    sys.path.insert(0, str(RUNTIME_DIR))

from chaldea_runtime.process_fence import (  # noqa: E402
    get_process_start_marker,
    is_pid_alive,
    terminate_single_pid,
    verify_process_exited,
)


class ProcessFenceTests(unittest.TestCase):
    def test_live_child_process_liveness_start_marker_and_termination(self) -> None:
        proc = subprocess.Popen(
            [sys.executable, "-c", "import time; time.sleep(30)"],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            shell=False,
        )
        try:
            marker = get_process_start_marker(proc.pid)
            self.assertIsNotNone(marker)
            self.assertTrue(is_pid_alive(proc.pid, expected_start_marker=marker))
            self.assertFalse(verify_process_exited(proc.pid, expected_start_marker=marker).confirmed_exited)

            # Wrong start marker detects PID reuse -> treats original as exited!
            self.assertFalse(is_pid_alive(proc.pid, expected_start_marker="wrong-marker-0"))

            # Single-target terminate kills exact PID and confirms exit.
            check = terminate_single_pid(proc.pid, expected_start_marker=marker, grace_seconds=3.0)
            proc.wait(timeout=5.0)
            self.assertTrue(check.confirmed_exited, check.reason)
            self.assertTrue(verify_process_exited(proc.pid, expected_start_marker=marker).confirmed_exited)
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait(timeout=5.0)

    def test_unrecorded_pid_fails_closed(self) -> None:
        res = verify_process_exited(None)
        self.assertFalse(res.confirmed_exited)
        self.assertEqual(res.reason, "pid_unrecorded")


if __name__ == "__main__":
    unittest.main()
