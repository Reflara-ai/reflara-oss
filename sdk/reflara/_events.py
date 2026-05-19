"""Frontend-compatible trace event schema.

The frontend at `frontend/src/types/trace.ts` defines the canonical event
shape that the Replay Studio consumes. This module mirrors it on the
Python side and provides a small builder API.

Wire format is plain `dict` (JSON-encodable) so the events can be
batched into a single ingest request without any extra serialization.
"""

from __future__ import annotations

import time
from typing import Any, Literal

# Event type discriminator (kept in lock-step with frontend EventType).
EventType = Literal[
    "agent.start",
    "agent.end",
    "llm.start",
    "llm.chunk",
    "llm.end",
    "tool.start",
    "tool.end",
    "memory.read",
    "memory.write",
    "retrieval.start",
    "retrieval.end",
    "provider.switch",
    "retry",
    "orchestration.decision",
    "cache.hit",
    "cache.miss",
    "error",
    "cancellation",
    "user.annotation",
]


def _ts_ns() -> int:
    return time.time_ns()


def _new_event_id() -> str:
    # Short, monotonically-sortable-ish id; UUIDs are wasteful here.
    return f"evt_{_ts_ns():x}"


def base_event(
    type_: EventType,
    *,
    trace_id: str,
    span_id: str,
    parent_span_id: str | None = None,
    duration_ns: int | None = None,
    **extra: Any,
) -> dict[str, Any]:
    """Construct the base envelope every event uses.

    Any extra keys flow through unchanged — each event variant is a
    superset of this base.
    """
    evt: dict[str, Any] = {
        "event_id": _new_event_id(),
        "trace_id": trace_id,
        "span_id": span_id,
        "timestamp_ns": _ts_ns(),
        "type": type_,
    }
    if parent_span_id is not None:
        evt["parent_span_id"] = parent_span_id
    if duration_ns is not None:
        evt["duration_ns"] = duration_ns
    evt.update(extra)
    return evt


# ── Convenience constructors ──────────────────────────────────────────


def agent_start(ctx: Any, agent_name: str, inputs: dict[str, Any] | None = None) -> dict[str, Any]:
    return base_event(
        "agent.start",
        trace_id=ctx.trace_id,
        span_id=ctx.span_id,
        parent_span_id=ctx.parent_span_id,
        agent_name=agent_name,
        input=inputs or {},
    )


def agent_end(
    ctx: Any,
    *,
    started_at_ns: int,
    status: str = "success",
    error: str | None = None,
    output: dict[str, Any] | None = None,
) -> dict[str, Any]:
    duration = _ts_ns() - started_at_ns
    return base_event(
        "agent.end",
        trace_id=ctx.trace_id,
        span_id=ctx.span_id,
        parent_span_id=ctx.parent_span_id,
        duration_ns=duration,
        status=status,
        error=error,
        output=output or {},
    )


def llm_start(
    ctx: Any, *, provider: str, model: str
) -> dict[str, Any]:
    return base_event(
        "llm.start",
        trace_id=ctx.trace_id,
        span_id=ctx.span_id,
        parent_span_id=ctx.parent_span_id,
        provider=provider,
        model=model,
    )


def llm_end(
    ctx: Any,
    *,
    started_at_ns: int,
    provider: str,
    model: str,
    prompt: str,
    response: str,
    prompt_tokens: int,
    completion_tokens: int,
    cost_usd: float,
    finish_reason: str = "stop",
    cached: bool = False,
) -> dict[str, Any]:
    duration_ns = _ts_ns() - started_at_ns
    return base_event(
        "llm.end",
        trace_id=ctx.trace_id,
        span_id=ctx.span_id,
        parent_span_id=ctx.parent_span_id,
        duration_ns=duration_ns,
        provider=provider,
        model=model,
        prompt=prompt[:4096],
        response=response[:4096],
        prompt_tokens=prompt_tokens,
        completion_tokens=completion_tokens,
        cost_usd=cost_usd,
        latency_ms=duration_ns // 1_000_000,
        finish_reason=finish_reason,
        cached=cached,
    )


def tool_start(ctx: Any, tool_name: str, inputs: dict[str, Any] | None = None) -> dict[str, Any]:
    return base_event(
        "tool.start",
        trace_id=ctx.trace_id,
        span_id=ctx.span_id,
        parent_span_id=ctx.parent_span_id,
        tool_name=tool_name,
        input=inputs or {},
    )


def tool_end(
    ctx: Any,
    *,
    tool_name: str,
    started_at_ns: int,
    status: str = "success",
    output: dict[str, Any] | None = None,
    error: str | None = None,
) -> dict[str, Any]:
    duration_ns = _ts_ns() - started_at_ns
    return base_event(
        "tool.end",
        trace_id=ctx.trace_id,
        span_id=ctx.span_id,
        parent_span_id=ctx.parent_span_id,
        duration_ns=duration_ns,
        tool_name=tool_name,
        status=status,
        output=output or {},
        error=error,
        latency_ms=duration_ns // 1_000_000,
    )


def error_event(
    ctx: Any, *, error_type: str, message: str, stack_trace: str | None = None
) -> dict[str, Any]:
    return base_event(
        "error",
        trace_id=ctx.trace_id,
        span_id=ctx.span_id,
        parent_span_id=ctx.parent_span_id,
        error_type=error_type,
        message=message[:2048],
        stack_trace=stack_trace,
    )


def retry_event(
    ctx: Any, *, attempt: int, max_attempts: int, backoff_ms: int, reason: str
) -> dict[str, Any]:
    return base_event(
        "retry",
        trace_id=ctx.trace_id,
        span_id=ctx.span_id,
        parent_span_id=ctx.parent_span_id,
        attempt=attempt,
        max_attempts=max_attempts,
        backoff_ms=backoff_ms,
        reason=reason,
    )


def provider_switch(
    ctx: Any, *, from_provider: str, to_provider: str, reason: str
) -> dict[str, Any]:
    return base_event(
        "provider.switch",
        trace_id=ctx.trace_id,
        span_id=ctx.span_id,
        parent_span_id=ctx.parent_span_id,
        from_provider=from_provider,
        to_provider=to_provider,
        reason=reason,
    )


def annotation(ctx: Any, key: str, value: Any) -> dict[str, Any]:
    return base_event(
        "user.annotation",
        trace_id=ctx.trace_id,
        span_id=ctx.span_id,
        parent_span_id=ctx.parent_span_id,
        key=key,
        value=value,
    )
