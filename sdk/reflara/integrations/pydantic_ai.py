"""PydanticAI integration via Agent.run wrapping.

PydanticAI doesn't have a stable callback contract yet — every release
churns. The most resilient hook is wrapping ``Agent.run`` itself, so
each invocation becomes one Reflara agent trace.

For tool calls inside the agent, PydanticAI dispatches through
``Tool.execute``-style methods which we also wrap. The result is a
parent agent.start/end pair wrapping per-tool tool.start/end events,
matching the LangChain shape so the Replay Studio renders both
identically.

Public surface:
    register() — install the hooks (idempotent)
"""

from __future__ import annotations

import functools
import inspect
import logging
import time
from typing import Any

from .. import _context, _events
from .._emitter import get_emitter

logger = logging.getLogger("reflara")


def register() -> None:
    """Wrap PydanticAI's Agent.run and tool dispatch."""
    try:
        from pydantic_ai import Agent  # type: ignore
    except ImportError as exc:
        raise ImportError("pydantic_ai is not installed") from exc

    _wrap_run(Agent)
    _try_wrap_tools()
    logger.debug("reflara: pydantic_ai hooks registered")


def _wrap_run(agent_cls: Any) -> None:
    if getattr(agent_cls, "__reflara_patched__", False):
        return

    for method_name in ("run", "run_sync", "run_stream"):
        original = getattr(agent_cls, method_name, None)
        if original is None:
            continue
        wrapped = _make_run_wrapper(original, method_name)
        setattr(agent_cls, method_name, wrapped)

    agent_cls.__reflara_patched__ = True


def _make_run_wrapper(original: Any, method_name: str) -> Any:
    is_async = inspect.iscoroutinefunction(original) or method_name == "run_stream"

    if is_async:

        @functools.wraps(original)
        async def aw(self: Any, *args: Any, **kwargs: Any) -> Any:
            name = getattr(self, "name", None) or getattr(self, "_name", None) or "agent"
            ctx = _context.TraceContext(agent_name=str(name))
            token = _context.set_current(ctx)
            started = time.time_ns()
            get_emitter().emit(_events.agent_start(ctx, str(name)))
            try:
                result = await original(self, *args, **kwargs)
                get_emitter().emit(
                    _events.agent_end(ctx, started_at_ns=started, status="success")
                )
                return result
            except BaseException as exc:
                get_emitter().emit(
                    _events.error_event(
                        ctx, error_type=type(exc).__name__, message=str(exc)
                    )
                )
                get_emitter().emit(
                    _events.agent_end(
                        ctx, started_at_ns=started, status="failed", error=str(exc)
                    )
                )
                raise
            finally:
                _context.reset(token)

        return aw

    @functools.wraps(original)
    def sw(self: Any, *args: Any, **kwargs: Any) -> Any:
        name = getattr(self, "name", None) or getattr(self, "_name", None) or "agent"
        ctx = _context.TraceContext(agent_name=str(name))
        token = _context.set_current(ctx)
        started = time.time_ns()
        get_emitter().emit(_events.agent_start(ctx, str(name)))
        try:
            result = original(self, *args, **kwargs)
            get_emitter().emit(
                _events.agent_end(ctx, started_at_ns=started, status="success")
            )
            return result
        except BaseException as exc:
            get_emitter().emit(
                _events.error_event(
                    ctx, error_type=type(exc).__name__, message=str(exc)
                )
            )
            get_emitter().emit(
                _events.agent_end(
                    ctx, started_at_ns=started, status="failed", error=str(exc)
                )
            )
            raise
        finally:
            _context.reset(token)

    return sw


def _try_wrap_tools() -> None:
    """Wrap PydanticAI's tool dispatch if the surface is detectable.

    The exact tool class differs across PydanticAI versions; if we
    can't find a stable target, we skip — LLM calls inside the agent
    will still be captured by the OpenAI / Anthropic auto-patches, so
    the trace is still useful.
    """
    candidates: list[Any] = []
    for import_path in (
        "pydantic_ai.tools.Tool",
        "pydantic_ai._tool.Tool",
        "pydantic_ai.tool.Tool",
    ):
        module, _, cls_name = import_path.rpartition(".")
        try:
            mod = __import__(module, fromlist=[cls_name])
            tool_cls = getattr(mod, cls_name, None)
        except Exception:
            tool_cls = None
        if tool_cls is not None:
            candidates.append(tool_cls)

    for cls in candidates:
        if getattr(cls, "__reflara_patched__", False):
            continue
        for method_name in ("call", "execute", "run"):
            original = getattr(cls, method_name, None)
            if original is None or not callable(original):
                continue
            wrapped = _wrap_tool_method(original, method_name)
            setattr(cls, method_name, wrapped)
        cls.__reflara_patched__ = True


def _wrap_tool_method(original: Any, _method_name: str) -> Any:
    is_async = inspect.iscoroutinefunction(original)
    if is_async:

        @functools.wraps(original)
        async def aw(self: Any, *args: Any, **kwargs: Any) -> Any:
            tool_name = getattr(self, "name", None) or getattr(
                self, "_name", "tool"
            )
            ctx = _context.push_span()
            token = _context.set_current(ctx)
            started = time.time_ns()
            get_emitter().emit(_events.tool_start(ctx, str(tool_name)))
            try:
                result = await original(self, *args, **kwargs)
                get_emitter().emit(
                    _events.tool_end(
                        ctx, tool_name=str(tool_name), started_at_ns=started
                    )
                )
                return result
            except BaseException as exc:
                get_emitter().emit(
                    _events.tool_end(
                        ctx,
                        tool_name=str(tool_name),
                        started_at_ns=started,
                        status="failed",
                        error=str(exc),
                    )
                )
                raise
            finally:
                _context.reset(token)

        return aw

    @functools.wraps(original)
    def sw(self: Any, *args: Any, **kwargs: Any) -> Any:
        tool_name = getattr(self, "name", None) or getattr(self, "_name", "tool")
        ctx = _context.push_span()
        token = _context.set_current(ctx)
        started = time.time_ns()
        get_emitter().emit(_events.tool_start(ctx, str(tool_name)))
        try:
            result = original(self, *args, **kwargs)
            get_emitter().emit(
                _events.tool_end(ctx, tool_name=str(tool_name), started_at_ns=started)
            )
            return result
        except BaseException as exc:
            get_emitter().emit(
                _events.tool_end(
                    ctx,
                    tool_name=str(tool_name),
                    started_at_ns=started,
                    status="failed",
                    error=str(exc),
                )
            )
            raise
        finally:
            _context.reset(token)

    return sw
