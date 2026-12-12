"""Read-only parser for the `chaldea-harness` policy block in project `AGENTS.md`."""

from __future__ import annotations

from pathlib import Path
from typing import Dict, Optional

from ..supervisor import RoleBinding, RuntimePolicy

HARNESS_START = "<!-- chaldea-harness:start -->"
HARNESS_END = "<!-- chaldea-harness:end -->"
SEP = " \u00b7 "  # U+00B7 middle dot with one space each side

REQUIRED_ROLES = {
    "coordinator",
    "worker light",
    "worker standard",
    "worker hard",
    "reviewer",
}
OPTIONAL_ROLES = {
    "research",
    "verify",
    "worker fallback",
    "reviewer fallback",
}


class PolicyParseError(ValueError):
    """Raised when the `chaldea-harness` block in AGENTS.md is missing, duplicate, or malformed."""


def parse_harness_policy(
    agents_md_path: Path,
    worker_tier: str = "standard",
) -> RuntimePolicy:
    """Parse baseline `AGENTS.md` read-only and return a `RuntimePolicy` for `worker_tier`."""
    if worker_tier not in ("light", "standard", "hard"):
        raise PolicyParseError(f"Invalid worker tier: {worker_tier}")
    text = agents_md_path.read_text(encoding="utf-8")
    start_count = text.count(HARNESS_START)
    end_count = text.count(HARNESS_END)
    if start_count == 0 and end_count == 0:
        raise PolicyParseError(f"No chaldea-harness policy block found in {agents_md_path}")
    if start_count != 1 or end_count != 1:
        raise PolicyParseError(
            f"Malformed chaldea-harness markers (start={start_count}, end={end_count})"
        )
    s_idx = text.index(HARNESS_START) + len(HARNESS_START)
    e_idx = text.index(HARNESS_END)
    if e_idx < s_idx:
        raise PolicyParseError("chaldea-harness markers are out of order")

    block = text[s_idx:e_idx]
    bindings: Dict[str, RoleBinding] = {}
    approval: Optional[str] = None

    for raw_line in block.splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        if not line.startswith("- "):
            raise PolicyParseError(f"Unexpected line in chaldea-harness block: {line}")
        body = line[2:].strip()
        if ":" not in body:
            raise PolicyParseError(f"Malformed row (missing ':'): {line}")
        key, val = (part.strip() for part in body.split(":", 1))
        if key == "approval":
            if val not in ("auto", "ask"):
                raise PolicyParseError(f"Invalid approval value '{val}' (expected 'auto' or 'ask')")
            if approval is not None:
                raise PolicyParseError("Duplicate approval row")
            approval = val
            continue
        if key not in REQUIRED_ROLES and key not in OPTIONAL_ROLES:
            raise PolicyParseError(f"Unknown chaldea-harness role row: '{key}'")
        if key in bindings:
            raise PolicyParseError(f"Duplicate role row: '{key}'")
        parts = val.split(SEP)
        if len(parts) != 3 or any(not p.strip() for p in parts):
            raise PolicyParseError(
                f"Malformed binding for '{key}': expected 'harness · model · effort', got '{val}'"
            )
        bindings[key] = RoleBinding(
            harness=parts[0].strip(),
            model=parts[1].strip(),
            effort=parts[2].strip(),
        )

    missing = sorted(REQUIRED_ROLES - set(bindings))
    if missing:
        raise PolicyParseError(f"Missing required chaldea-harness rows: {', '.join(missing)}")

    return RuntimePolicy(
        coordinator=bindings["coordinator"],
        worker=bindings[f"worker {worker_tier}"],
        reviewer=bindings["reviewer"],
        worker_fallback=bindings.get("worker fallback"),
        reviewer_fallback=bindings.get("reviewer fallback"),
        approval=approval or "ask",
    )
