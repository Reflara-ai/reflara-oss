"""Per-agent execution context for trace correlation.

Every LLM call, tool call, retrieval, and memory event needs to be
associated with the agent run it belongs to. This module exposes a
ContextVar-backed scope that:

    - groups all events emitted while it is active under one trace_id
    - tracks the active span (so child spans know their parent)
    - is async-task-safe via contextvars (each asyncio task / thread
      gets an independent copy on entry)

The model:

    trace_id  = id of a single agent run (one full invocation)
    span_id   = id of a single node (one LLM call, one tool call, etc.)
    parent_span_id = id of the parent span (the agent that called this LLM)

This is the minimum needed to reconstruct an execution graph from a
linear event stream — the same model the frontend expects.
"""

from __future__ import annotations

import contextvars
import time
import uuid
from dataclasses import dataclass, field


def _now_ns() -> int:
    return time.time_ns()


def _new_id() -> str:
    return uuid.uuid4().hex


@dataclass
class TraceContext:
    """Active trace + span pair flowing through a single agent run."""

    trace_id: str = field(default_factory=_new_id)
    span_id: str = field(default_factory=_new_id)
    parent_span_id: str | None = None
    agent_name: str = "unknown"
    started_at_ns: int = field(default_factory=_now_ns)
    workspace_id: str | None = None


# Module-level ContextVar — async-task safe.
_current: contextvars.ContextVar[TraceContext | None] = contextvars.ContextVar(
    "reflara_trace_context", default=None
)


def current() -> TraceContext | None:
    """Return the trace context active in the current task / thread."""
    return _current.get()


def set_current(ctx: TraceContext | None) -> contextvars.Token[TraceContext | None]:
    """Replace the active context, returning a Token for restoration."""
    return _current.set(ctx)


def reset(token: contextvars.Token[TraceContext | None]) -> None:
    """Restore a previous context using a Token from `set_current`."""
    _current.reset(token)


def push_span(parent: TraceContext | None = None) -> TraceContext:
    """Create a child span sharing the parent's trace_id.

    If `parent` is None, uses the currently active context. If no
    context is active, starts a fresh top-level trace (anonymous mode).
    """
    parent = parent or current()
    if parent is None:
        return TraceContext()
    return TraceContext(
        trace_id=parent.trace_id,
        span_id=_new_id(),
        parent_span_id=parent.span_id,
        agent_name=parent.agent_name,
        workspace_id=parent.workspace_id,
    )
