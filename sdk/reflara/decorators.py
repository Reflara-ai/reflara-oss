"""High-level decorators for instrumenting AI code.

Three public decorators:

    @trace_agent(name="support")     # marks the top of an agent run
    @trace_step(name="retrieval")    # marks a sub-step inside an agent
    @trace(provider=..., model=...)  # legacy: wrap a single LLM call

All decorators are fire-and-forget — they enqueue events through
``_emitter`` and never block on the wire.

The decorators are compatible with both sync and async functions and
preserve the function's signature and metadata (functools.wraps).
"""

from __future__ import annotations

import functools
import inspect
import time
import traceback
from collections.abc import Callable
from typing import Any, TypeVar

from . import _context, _events
from ._emitter import get_emitter

F = TypeVar("F", bound=Callable[..., Any])


def trace_agent(
    name: str | None = None,
    *,
    capture_inputs: bool = False,
) -> Callable[[F], F]:
    """Mark a function as the entry point of an agent run.

    Every Reflara trace is rooted at an agent.start / agent.end pair.
    Calls to other Reflara primitives (auto-patched LLM SDKs,
    @trace_step, ``annotate``) made inside the decorated function are
    attached to this agent's trace_id.

    Args:
        name: Human-readable agent name shown in the dashboard. If
            None, the wrapped function's ``__qualname__`` is used.
        capture_inputs: When True, the function's arguments are
            serialized into the agent.start event. Off by default since
            agent inputs are often large prompts.

    Usage::

        @reflara.trace_agent(name="support")
        async def support_agent(query: str): ...
    """

    def decorator(fn: F) -> F:
        agent_name = name or getattr(fn, "__qualname__", "agent")
        if inspect.iscoroutinefunction(fn):

            @functools.wraps(fn)
            async def aw(*args: Any, **kwargs: Any) -> Any:
                ctx = _context.TraceContext(agent_name=agent_name)
                token = _context.set_current(ctx)
                started = time.time_ns()
                inputs = _maybe_inputs(fn, args, kwargs) if capture_inputs else None
                get_emitter().emit(_events.agent_start(ctx, agent_name, inputs))
                try:
                    result = await fn(*args, **kwargs)
                    get_emitter().emit(
                        _events.agent_end(ctx, started_at_ns=started, status="success")
                    )
                    return result
                except BaseException as exc:
                    _emit_unhandled_error(ctx, exc)
                    get_emitter().emit(
                        _events.agent_end(
                            ctx,
                            started_at_ns=started,
                            status="failed",
                            error=str(exc),
                        )
                    )
                    raise
                finally:
                    _context.reset(token)

            return aw  # type: ignore[return-value]

        @functools.wraps(fn)
        def sw(*args: Any, **kwargs: Any) -> Any:
            ctx = _context.TraceContext(agent_name=agent_name)
            token = _context.set_current(ctx)
            started = time.time_ns()
            inputs = _maybe_inputs(fn, args, kwargs) if capture_inputs else None
            get_emitter().emit(_events.agent_start(ctx, agent_name, inputs))
            try:
                result = fn(*args, **kwargs)
                get_emitter().emit(
                    _events.agent_end(ctx, started_at_ns=started, status="success")
                )
                return result
            except BaseException as exc:
                _emit_unhandled_error(ctx, exc)
                get_emitter().emit(
                    _events.agent_end(
                        ctx, started_at_ns=started, status="failed", error=str(exc)
                    )
                )
                raise
            finally:
                _context.reset(token)

        return sw  # type: ignore[return-value]

    return decorator


def trace_step(
    name: str,
    *,
    kind: str = "tool",
    capture_inputs: bool = False,
) -> Callable[[F], F]:
    """Mark a sub-step inside an agent run.

    Emits a span as either ``tool.start``/``tool.end`` (default) or
    ``retrieval.start``/``retrieval.end`` if ``kind="retrieval"``.

    Args:
        name: The tool / step name.
        kind: ``"tool"`` (default) or ``"retrieval"``.
        capture_inputs: Serialize args into the start event.

    Usage::

        @reflara.trace_step("retrieve_docs", kind="retrieval")
        async def retrieve(q: str): ...
    """

    def decorator(fn: F) -> F:
        if inspect.iscoroutinefunction(fn):

            @functools.wraps(fn)
            async def aw(*args: Any, **kwargs: Any) -> Any:
                ctx = _context.push_span()
                token = _context.set_current(ctx)
                started = time.time_ns()
                inputs = _maybe_inputs(fn, args, kwargs) if capture_inputs else None
                if kind == "retrieval":
                    get_emitter().emit(
                        _events.base_event(
                            "retrieval.start",
                            trace_id=ctx.trace_id,
                            span_id=ctx.span_id,
                            parent_span_id=ctx.parent_span_id,
                            query=str(inputs or {}),
                        )
                    )
                else:
                    get_emitter().emit(_events.tool_start(ctx, name, inputs))
                try:
                    result = await fn(*args, **kwargs)
                    _emit_step_end(ctx, kind, name, started, result, None)
                    return result
                except BaseException as exc:
                    _emit_step_end(ctx, kind, name, started, None, exc)
                    raise
                finally:
                    _context.reset(token)

            return aw  # type: ignore[return-value]

        @functools.wraps(fn)
        def sw(*args: Any, **kwargs: Any) -> Any:
            ctx = _context.push_span()
            token = _context.set_current(ctx)
            started = time.time_ns()
            inputs = _maybe_inputs(fn, args, kwargs) if capture_inputs else None
            if kind == "retrieval":
                get_emitter().emit(
                    _events.base_event(
                        "retrieval.start",
                        trace_id=ctx.trace_id,
                        span_id=ctx.span_id,
                        parent_span_id=ctx.parent_span_id,
                        query=str(inputs or {}),
                    )
                )
            else:
                get_emitter().emit(_events.tool_start(ctx, name, inputs))
            try:
                result = fn(*args, **kwargs)
                _emit_step_end(ctx, kind, name, started, result, None)
                return result
            except BaseException as exc:
                _emit_step_end(ctx, kind, name, started, None, exc)
                raise
            finally:
                _context.reset(token)

        return sw  # type: ignore[return-value]

    return decorator


def annotate(key: str, value: Any) -> None:
    """Attach an arbitrary annotation to the current trace.

    Useful for shipping user_id, experiment name, request id, etc.
    No-op if no agent is active.
    """
    ctx = _context.current()
    if ctx is None:
        return
    get_emitter().emit(_events.annotation(ctx, key, value))


# ──────────────────────────────────────────────────────────────────────
# Legacy: ``@trace`` (kept for back-compat with the old SDK examples)
# ──────────────────────────────────────────────────────────────────────


def trace(
    *,
    provider: str = "unknown",
    model_name: str = "unknown",
    project_id: Any | None = None,  # noqa: ARG001 — kept for back-compat
    client: Any | None = None,  # noqa: ARG001 — kept for back-compat
) -> Callable[[F], F]:
    """Legacy decorator wrapping a function as a single LLM call.

    Prefer ``trace_agent`` + auto-patching for new code. This is kept
    for users on the old SDK examples and routes through the same
    fire-and-forget emitter.
    """

    def decorator(fn: F) -> F:
        is_async = inspect.iscoroutinefunction(fn)
        if is_async:

            @functools.wraps(fn)
            async def aw(*args: Any, **kwargs: Any) -> Any:
                ctx = _context.push_span()
                token = _context.set_current(ctx)
                started = time.time_ns()
                get_emitter().emit(
                    _events.llm_start(ctx, provider=provider, model=model_name)
                )
                try:
                    result = await fn(*args, **kwargs)
                    get_emitter().emit(
                        _events.llm_end(
                            ctx,
                            started_at_ns=started,
                            provider=provider,
                            model=model_name,
                            prompt=_extract_prompt(args, kwargs),
                            response=_extract_response(result),
                            prompt_tokens=0,
                            completion_tokens=0,
                            cost_usd=0.0,
                        )
                    )
                    return result
                except BaseException as exc:
                    _emit_unhandled_error(ctx, exc)
                    get_emitter().emit(
                        _events.llm_end(
                            ctx,
                            started_at_ns=started,
                            provider=provider,
                            model=model_name,
                            prompt=_extract_prompt(args, kwargs),
                            response="",
                            prompt_tokens=0,
                            completion_tokens=0,
                            cost_usd=0.0,
                            finish_reason="error",
                        )
                    )
                    raise
                finally:
                    _context.reset(token)

            return aw  # type: ignore[return-value]

        @functools.wraps(fn)
        def sw(*args: Any, **kwargs: Any) -> Any:
            ctx = _context.push_span()
            token = _context.set_current(ctx)
            started = time.time_ns()
            get_emitter().emit(
                _events.llm_start(ctx, provider=provider, model=model_name)
            )
            try:
                result = fn(*args, **kwargs)
                get_emitter().emit(
                    _events.llm_end(
                        ctx,
                        started_at_ns=started,
                        provider=provider,
                        model=model_name,
                        prompt=_extract_prompt(args, kwargs),
                        response=_extract_response(result),
                        prompt_tokens=0,
                        completion_tokens=0,
                        cost_usd=0.0,
                    )
                )
                return result
            except BaseException as exc:
                _emit_unhandled_error(ctx, exc)
                get_emitter().emit(
                    _events.llm_end(
                        ctx,
                        started_at_ns=started,
                        provider=provider,
                        model=model_name,
                        prompt=_extract_prompt(args, kwargs),
                        response="",
                        prompt_tokens=0,
                        completion_tokens=0,
                        cost_usd=0.0,
                        finish_reason="error",
                    )
                )
                raise
            finally:
                _context.reset(token)

        return sw  # type: ignore[return-value]

    return decorator


# ──────────────────────────────────────────────────────────────────────
# helpers
# ──────────────────────────────────────────────────────────────────────


def _maybe_inputs(
    fn: Callable[..., Any], args: tuple[Any, ...], kwargs: dict[str, Any]
) -> dict[str, Any]:
    """Bind args to parameter names; tolerate signature mismatches."""
    try:
        sig = inspect.signature(fn)
        bound = sig.bind_partial(*args, **kwargs)
        return {k: _safe_jsonable(v) for k, v in bound.arguments.items()}
    except Exception:
        return {"args": _safe_jsonable(args), "kwargs": _safe_jsonable(kwargs)}


def _safe_jsonable(value: Any) -> Any:
    """Best-effort coerce to a JSON-safe value; truncate long strings."""
    if value is None or isinstance(value, (bool, int, float)):
        return value
    if isinstance(value, str):
        return value[:1024]
    if isinstance(value, (list, tuple)):
        return [_safe_jsonable(v) for v in list(value)[:32]]
    if isinstance(value, dict):
        return {str(k): _safe_jsonable(v) for k, v in list(value.items())[:64]}
    return repr(value)[:1024]


def _emit_step_end(
    ctx: Any,
    kind: str,
    name: str,
    started_at_ns: int,
    result: Any,
    exc: BaseException | None,
) -> None:
    status = "failed" if exc is not None else "success"
    if kind == "retrieval":
        # We don't know chunks without the user telling us — just close
        # the span. Counts/chunks can be added via ``annotate``.
        get_emitter().emit(
            _events.base_event(
                "retrieval.end",
                trace_id=ctx.trace_id,
                span_id=ctx.span_id,
                parent_span_id=ctx.parent_span_id,
                duration_ns=time.time_ns() - started_at_ns,
                query="",
                chunks_count=0,
                latency_ms=(time.time_ns() - started_at_ns) // 1_000_000,
                chunks=[],
            )
        )
    else:
        get_emitter().emit(
            _events.tool_end(
                ctx,
                tool_name=name,
                started_at_ns=started_at_ns,
                status=status,
                output={"result": _safe_jsonable(result)} if result is not None else {},
                error=str(exc) if exc else None,
            )
        )


def _emit_unhandled_error(ctx: Any, exc: BaseException) -> None:
    try:
        tb = "".join(traceback.format_exception(type(exc), exc, exc.__traceback__))
    except Exception:
        tb = None
    get_emitter().emit(
        _events.error_event(
            ctx, error_type=type(exc).__name__, message=str(exc), stack_trace=tb
        )
    )


def _extract_prompt(args: tuple[Any, ...], kwargs: dict[str, Any]) -> str:
    for key in ("prompt", "message", "messages", "content", "text"):
        if key in kwargs:
            val = kwargs[key]
            if isinstance(val, str):
                return val[:4096]
            if isinstance(val, list):
                parts = [
                    m.get("content", "") if isinstance(m, dict) else str(m)
                    for m in val
                ]
                return " ".join(str(p) for p in parts)[:4096]
    if args:
        first = args[1] if len(args) > 1 else args[0]
        if isinstance(first, str):
            return first[:4096]
    return ""


def _extract_response(result: Any) -> str:
    if result is None:
        return ""
    if isinstance(result, str):
        return result[:4096]
    if isinstance(result, dict):
        for key in ("content", "text", "message", "output"):
            if key in result:
                return str(result[key])[:4096]
    try:
        return str(result.choices[0].message.content)[:4096]
    except AttributeError:
        pass
    try:
        return str(result.content[0].text)[:4096]
    except (AttributeError, IndexError):
        pass
    return str(result)[:4096]
