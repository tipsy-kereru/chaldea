"""Optional single-host unattended orchestration runtime for Chaldea (Issue #9 / D032).

Standard-library Python 3.9+ implementation with SQLite WAL persistence, monotonic lease
fencing, transactional receive-before-ACK outbox scheduling, deterministic disk/path gates,
and Codex/Claude Code harness adapters.
"""

__all__ = [
    "models",
    "store",
    "scheduler",
    "decisions",
    "trace_export",
]
