"""Single-target process liveness verification and fencing (D027 / D030 compliant).

Hardened across Windows (64-bit HANDLE `c_void_p`, `use_last_error=True`, single-handle
`GetProcessTimes`), Linux (`/proc/<pid>/stat` start time + zombie `Z` detection), and macOS
(`ps -o lstart=`). Never uses blanket kills (`pkill` / `taskkill /IM`). Unverifiable liveness
or missing identity markers fail closed (`confirmed_exited=False`).
"""

from __future__ import annotations

import ctypes
from dataclasses import dataclass
import os
from pathlib import Path
import signal
import subprocess
import sys
import time
from typing import Optional, Tuple


@dataclass(frozen=True)
class ProcessExitCheck:
    confirmed_exited: bool
    reason: str


if os.name == "nt":
    _KERNEL32 = ctypes.WinDLL("kernel32", use_last_error=True)

    class _FILETIME(ctypes.Structure):
        _fields_ = [("dwLowDateTime", ctypes.c_uint32), ("dwHighDateTime", ctypes.c_uint32)]

    _KERNEL32.OpenProcess.argtypes = [ctypes.c_uint32, ctypes.c_int, ctypes.c_uint32]
    _KERNEL32.OpenProcess.restype = ctypes.c_void_p
    _KERNEL32.GetExitCodeProcess.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_uint32)]
    _KERNEL32.GetExitCodeProcess.restype = ctypes.c_int
    _KERNEL32.GetProcessTimes.argtypes = [
        ctypes.c_void_p,
        ctypes.POINTER(_FILETIME),
        ctypes.POINTER(_FILETIME),
        ctypes.POINTER(_FILETIME),
        ctypes.POINTER(_FILETIME),
    ]
    _KERNEL32.GetProcessTimes.restype = ctypes.c_int
    _KERNEL32.CloseHandle.argtypes = [ctypes.c_void_p]
    _KERNEL32.CloseHandle.restype = ctypes.c_int

    def _win_creation_marker_from_handle(handle: int) -> Optional[str]:
        creation, exit_t, kernel_t, user_t = _FILETIME(), _FILETIME(), _FILETIME(), _FILETIME()
        ok = _KERNEL32.GetProcessTimes(
            handle,
            ctypes.byref(creation),
            ctypes.byref(exit_t),
            ctypes.byref(kernel_t),
            ctypes.byref(user_t),
        )
        if not ok:
            return None
        return f"{creation.dwHighDateTime}:{creation.dwLowDateTime}"


def _linux_proc_stat(pid: int) -> Optional[Tuple[str, str]]:
    """Return `(state_char, starttime_ticks)` from `/proc/<pid>/stat`, or None."""
    proc_stat = Path(f"/proc/{pid}/stat")
    if not proc_stat.is_file():
        return None
    try:
        text = proc_stat.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return None
    rparen = text.rfind(")")
    if rparen < 0:
        return None
    fields = text[rparen + 2 :].split()
    if len(fields) <= 19:
        return None
    return fields[0], fields[19]


def _macos_start_marker(pid: int) -> Optional[str]:
    try:
        proc = subprocess.run(
            ["ps", "-o", "lstart=", "-p", str(pid)],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=5.0,
            shell=False,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired):
        return None
    if proc.returncode != 0:
        return None
    marker = proc.stdout.strip()
    return marker or None


def get_process_start_marker(pid: int) -> Optional[str]:
    """Return an OS-level process creation marker for PID reuse detection, or None if unavailable."""
    if pid <= 0:
        return None
    if os.name == "nt":
        PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
        handle = _KERNEL32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, int(pid))
        if not handle:
            return None
        try:
            return _win_creation_marker_from_handle(handle)
        finally:
            _KERNEL32.CloseHandle(handle)
    if sys.platform.startswith("linux"):
        parsed = _linux_proc_stat(pid)
        return parsed[1] if parsed is not None else None
    if sys.platform == "darwin":
        return _macos_start_marker(pid)
    return None


def is_pid_alive(pid: int, expected_start_marker: Optional[str] = None) -> Optional[bool]:
    """Return True if exact PID is running, False if confirmed exited, None if unverifiable."""
    if pid <= 0:
        return False
    if os.name == "nt":
        PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
        STILL_ACTIVE = 259
        handle = _KERNEL32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, int(pid))
        if not handle:
            err = ctypes.get_last_error()
            # ERROR_INVALID_PARAMETER (87) means PID does not exist.
            return False if err == 87 else None
        try:
            code = ctypes.c_uint32(0)
            if not _KERNEL32.GetExitCodeProcess(handle, ctypes.byref(code)):
                return None
            if code.value != STILL_ACTIVE:
                return False
            if expected_start_marker is not None:
                actual = _win_creation_marker_from_handle(handle)
                if actual is None:
                    return None
                if actual != expected_start_marker:
                    return False
            return True
        finally:
            _KERNEL32.CloseHandle(handle)

    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    except PermissionError:
        return None
    except OSError:
        return None

    if sys.platform.startswith("linux"):
        parsed = _linux_proc_stat(pid)
        if parsed is None:
            return False if expected_start_marker is None else None
        state_ch, actual_start = parsed
        if state_ch in ("Z", "X", "x"):
            return False
        if expected_start_marker is not None and actual_start != expected_start_marker:
            return False
        return True

    if expected_start_marker is not None:
        actual = get_process_start_marker(pid)
        if actual is None:
            return None
        if actual != expected_start_marker:
            return False
    return True


def verify_process_exited(
    pid: Optional[int],
    expected_start_marker: Optional[str] = None,
) -> ProcessExitCheck:
    """Confirm whether a prior worker PID has definitely exited (never guess)."""
    if pid is None:
        return ProcessExitCheck(confirmed_exited=False, reason="pid_unrecorded")
    alive = is_pid_alive(pid, expected_start_marker=expected_start_marker)
    if alive is False:
        return ProcessExitCheck(confirmed_exited=True, reason="exited")
    if alive is True:
        return ProcessExitCheck(confirmed_exited=False, reason="still_running")
    return ProcessExitCheck(confirmed_exited=False, reason="liveness_unverifiable")


def terminate_single_pid(
    pid: int,
    expected_start_marker: Optional[str] = None,
    grace_seconds: float = 2.0,
) -> ProcessExitCheck:
    """Stop one verified run-owned PID (never a blanket kill) and verify exit.

    Fails closed if identity/start-marker cannot be confirmed immediately before signalling.
    """
    alive = is_pid_alive(pid, expected_start_marker=expected_start_marker)
    if alive is False:
        return ProcessExitCheck(confirmed_exited=True, reason="already_exited")
    if alive is None:
        return ProcessExitCheck(confirmed_exited=False, reason="identity_unverifiable")

    if expected_start_marker is not None:
        actual = get_process_start_marker(pid)
        if actual is None:
            return ProcessExitCheck(confirmed_exited=False, reason="start_marker_unverifiable")
        if actual != expected_start_marker:
            return ProcessExitCheck(confirmed_exited=True, reason="pid_reused_original_exited")

    if os.name == "nt":
        subprocess.run(
            ["taskkill", "/PID", str(pid), "/T", "/F"],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            check=False,
            shell=False,
        )
    else:
        try:
            os.kill(pid, signal.SIGTERM)
        except ProcessLookupError:
            return ProcessExitCheck(confirmed_exited=True, reason="exited_before_signal")
        except PermissionError:
            return ProcessExitCheck(confirmed_exited=False, reason="signal_permission_denied")

    deadline = time.monotonic() + max(0.1, grace_seconds)
    while time.monotonic() < deadline:
        if is_pid_alive(pid, expected_start_marker=expected_start_marker) is False:
            return ProcessExitCheck(confirmed_exited=True, reason="terminated")
        time.sleep(0.05)

    if os.name != "nt":
        # Re-verify exact PID identity immediately before SIGKILL (R1-09).
        recheck = is_pid_alive(pid, expected_start_marker=expected_start_marker)
        if recheck is False:
            return ProcessExitCheck(confirmed_exited=True, reason="exited")
        if recheck is None:
            return ProcessExitCheck(confirmed_exited=False, reason="identity_unverifiable_before_sigkill")
        try:
            os.kill(pid, signal.SIGKILL)
        except ProcessLookupError:
            return ProcessExitCheck(confirmed_exited=True, reason="exited")
        except PermissionError:
            return ProcessExitCheck(confirmed_exited=False, reason="sigkill_permission_denied")
        time.sleep(0.1)

    return verify_process_exited(pid, expected_start_marker=expected_start_marker)
