"""Export persisted SQLite runtime traces to `formal/ChaldeaFormal/RuntimeTrace.lean` JSON."""

from __future__ import annotations

import json
from pathlib import Path
import subprocess
from typing import Any, Dict, List, Optional

from .store import StateStore


def export_runtime_trace(
    store: StateStore,
    run_id: str,
    description: Optional[str] = None,
) -> Dict[str, Any]:
    """Convert a run's `trace_events` into the strict schema accepted by `chaldea-trace --runtime-single`."""
    run = store.get_run(run_id)
    tasks = store.list_tasks(run_id)
    raw_events = store.read_raw_trace_events(run_id)

    rev_map: Dict[str, int] = {}

    def map_rev(val: Any) -> int:
        if isinstance(val, int):
            return val
        key = str(val)
        if key not in rev_map:
            rev_map[key] = len(rev_map) + 1
        return rev_map[key]

    events: List[Dict[str, Any]] = []
    for raw in raw_events:
        ev = dict(raw)
        if "rev" in ev and ev["rev"] is not None:
            ev["rev"] = map_rev(ev["rev"])
        events.append(ev)

    return {
        "description": description or f"Exported Chaldea runtime trace for run {run_id}",
        "tasks": [t.task_id for t in tasks],
        "budget": run.budget_max_turns,
        "events": events,
    }


def write_runtime_trace(
    store: StateStore,
    run_id: str,
    output_path: Path,
    description: Optional[str] = None,
) -> Path:
    data = export_runtime_trace(store, run_id, description=description)
    output_path.parent.mkdir(parents=True, exist_ok=True)
    output_path.write_text(json.dumps(data, indent=1) + "\n", encoding="utf-8")
    return output_path


def replay_with_lean_checker(
    trace_path: Path,
    checker_binary: Path,
) -> subprocess.CompletedProcess:
    """Invoke `chaldea-trace --runtime-single <trace_path>` and return its process result."""
    return subprocess.run(
        [str(checker_binary), "--runtime-single", str(trace_path)],
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        shell=False,
        check=False,
    )
