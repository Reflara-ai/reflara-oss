"""Jupyter / notebook helpers for Reflara replay artifacts.

Loads a `.nrt` artifact through the native bindings and returns
shapes that play well with pandas / matplotlib. Pandas is an
*optional* dependency — the module degrades to plain dicts if it's
not installed, so the helper itself doesn't pull in the dataframe
stack.

Example:

    from reflara import notebook
    artifact = notebook.load("hello.nrt")
    df = notebook.events_dataframe(artifact)      # pandas DataFrame
    summary = notebook.summary(artifact)          # dict
    notebook.print_summary(artifact)              # text
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

try:  # pragma: no cover - exercised at import time
    import pandas as _pd  # type: ignore[import-untyped]
    _HAVE_PANDAS = True
except Exception:  # pragma: no cover
    _pd = None  # type: ignore[assignment]
    _HAVE_PANDAS = False

try:
    import reflara_native as _native  # type: ignore[import-untyped]
except Exception:  # pragma: no cover - graceful degradation
    _native = None  # type: ignore[assignment]


def _require_native() -> Any:
    if _native is None:
        raise ImportError(
            "reflara_native is not installed; build the bindings with "
            "`maturin develop` from bindings/python, or install the wheel."
        )
    return _native


def load(path: str | Path) -> dict[str, Any]:
    """Load a replay artifact (`.nrt`) into a plain dict.

    Returns `{"header": {...}, "events": [...]}` matching the JSON
    form of `reflara_replay::ReplayArtifact`.
    """
    native = _require_native()
    return native.read_artifact(str(path))


def load_bytes(data: bytes) -> dict[str, Any]:
    """Decode an in-memory replay artifact."""
    return _require_native().decode_artifact(data)


def events_dataframe(artifact: dict[str, Any]):
    """Return events as a pandas DataFrame, one row per event.

    Falls back to a list of dicts if pandas isn't installed.
    """
    events = artifact.get("events", [])
    if not _HAVE_PANDAS:
        return events
    rows = []
    for evt in events:
        row = {
            "event_id": evt.get("event_id"),
            "span_id": evt.get("span_id"),
            "parent_span_id": evt.get("parent_span_id"),
            "timestamp_ns": evt.get("timestamp_ns"),
            "duration_ns": evt.get("duration_ns"),
            "kind": evt.get("type"),
        }
        # Pull out a few common payload fields for convenience.
        for k in ("model", "provider", "tool_name", "agent_name",
                  "prompt_tokens", "completion_tokens", "cost_usd",
                  "latency_ms", "status", "error_type", "error"):
            if k in evt:
                row[k] = evt[k]
        rows.append(row)
    return _pd.DataFrame(rows)


def latency_by_kind(artifact: dict[str, Any]):
    """Return a per-kind latency summary.

    With pandas installed: returns a DataFrame indexed by event kind.
    Without pandas: returns a list of dicts.
    """
    rows = []
    by_kind: dict[str, list[int]] = {}
    for evt in artifact.get("events", []):
        d = evt.get("duration_ns")
        if d is None:
            continue
        by_kind.setdefault(evt.get("type", "unknown"), []).append(int(d))
    for kind, samples in by_kind.items():
        samples_sorted = sorted(samples)
        n = len(samples_sorted)
        rows.append(
            {
                "kind": kind,
                "count": n,
                "mean_ms": (sum(samples_sorted) / n) / 1e6,
                "p50_ms": samples_sorted[int((n - 1) * 0.5)] / 1e6,
                "p95_ms": samples_sorted[int((n - 1) * 0.95)] / 1e6,
                "p99_ms": samples_sorted[int((n - 1) * 0.99)] / 1e6,
                "max_ms": samples_sorted[-1] / 1e6,
            }
        )
    if _HAVE_PANDAS:
        return _pd.DataFrame(rows).set_index("kind").sort_values("p95_ms", ascending=False)
    return rows


def summary(artifact: dict[str, Any]) -> dict[str, Any]:
    """One-glance summary of a replay artifact."""
    header = artifact.get("header", {})
    events = artifact.get("events", [])
    duration_ns = header.get("ended_at_ns", 0) - header.get("started_at_ns", 0)
    cost = 0.0
    prompt_tokens = 0
    completion_tokens = 0
    error_count = 0
    span_set: set[str] = set()
    for evt in events:
        span_set.add(evt.get("span_id", ""))
        if evt.get("type") == "llm.end":
            cost += float(evt.get("cost_usd", 0.0))
            prompt_tokens += int(evt.get("prompt_tokens", 0))
            completion_tokens += int(evt.get("completion_tokens", 0))
        elif evt.get("type") == "error":
            error_count += 1
    return {
        "trace_id": header.get("trace_id"),
        "agent_name": header.get("agent_name"),
        "schema_version": header.get("schema_version"),
        "event_count": len(events),
        "span_count": len(span_set),
        "duration_ms": duration_ns / 1e6,
        "error_count": error_count,
        "total_cost_usd": cost,
        "prompt_tokens": prompt_tokens,
        "completion_tokens": completion_tokens,
        "content_hash": header.get("content_hash"),
    }


def print_summary(artifact: dict[str, Any]) -> None:
    """Pretty-print a summary block."""
    s = summary(artifact)
    for k, v in s.items():
        print(f"{k:>18}  {v}")


def validate(artifact_path: str | Path) -> dict[str, Any]:
    """Run validation through the native binding. Returns the report
    as a plain dict.
    """
    native = _require_native()
    with open(artifact_path, "rb") as fh:
        return native.validate_bytes(fh.read())


def analyze(artifact_path: str | Path) -> dict[str, Any]:
    """Run all built-in analyzers; returns the structured report."""
    native = _require_native()
    with open(artifact_path, "rb") as fh:
        return native.analyze_bytes(fh.read())


def check_rules(artifact_path: str | Path, rule_pack: dict[str, Any]) -> dict[str, Any]:
    """Run a declarative rule pack (`reflara_rules::RulePack`)
    against an artifact.
    """
    native = _require_native()
    with open(artifact_path, "rb") as fh:
        return native.check_rules(fh.read(), json.dumps(rule_pack))


def import_jsonl(jsonl_text: str) -> bytes:
    """Convert canonical TraceEvent JSONL to a `.nrt` byte buffer."""
    return bytes(_require_native().import_jsonl_to_bytes(jsonl_text))


def import_openai_log(jsonl_text: str) -> bytes:
    """Convert an OpenAI chat-completion log to a `.nrt` byte buffer."""
    return bytes(_require_native().import_openai_log_to_bytes(jsonl_text))


def import_anthropic_log(jsonl_text: str) -> bytes:
    """Convert an Anthropic Messages log to a `.nrt` byte buffer."""
    return bytes(_require_native().import_anthropic_log_to_bytes(jsonl_text))


__all__ = [
    "load",
    "load_bytes",
    "events_dataframe",
    "latency_by_kind",
    "summary",
    "print_summary",
    "validate",
    "analyze",
    "check_rules",
    "import_jsonl",
    "import_openai_log",
    "import_anthropic_log",
]
