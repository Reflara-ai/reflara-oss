"""Automatic instrumentation for popular LLM SDKs.

This module replaces the old, broken implementation that tried to patch
``OpenAI.chat.completions.create`` at the class level — that attribute
does not exist there because ``chat`` is built per-instance.

Correct hook points:
    - ``openai.resources.chat.completions.Completions.create``
    - ``openai.resources.chat.completions.AsyncCompletions.create``
    - ``anthropic.resources.messages.Messages.create``
    - ``anthropic.resources.messages.AsyncMessages.create``

These are the classes whose instances back ``client.chat.completions``
and ``client.messages``, so patching their ``create`` reliably catches
every call through every client.

All emitted events use the frontend-canonical schema from
``_events.py`` and are pushed through the non-blocking emitter
configured in ``_emitter.py`` — the fire-and-forget guarantee is
preserved for both sync and async callers, in or out of an event loop.
"""

from __future__ import annotations

import functools
import logging
import sys
import time
import traceback
from typing import Any, Callable

from . import _context, _events, _pricing
from ._emitter import get_emitter

logger = logging.getLogger("reflara")

# Track patches we've already applied to make init() idempotent and to
# allow uninstall() to put things back during tests / hot reloads.
_PATCHES: list[tuple[type, str, Callable[..., Any]]] = []
_INITIALIZED = False


def init(
    api_key: str,
    *,
    base_url: str = "http://localhost:8000",
    workspace_id: str | None = None,
    debug: bool = False,
    auto_patch: bool = True,
) -> None:
    """Initialize Reflara and (optionally) auto-patch every LLM SDK.

    Args:
        api_key: Reflara API key (``nr_...``).
        base_url: Reflara backend URL.
        workspace_id: Optional workspace UUID; otherwise inferred from
            the API key on the backend.
        debug: Emit verbose logs about patches and ingest failures.
        auto_patch: When True (default), patch every supported LLM
            SDK that is importable. Set False to wire things up
            manually with the decorators API only.

    Calling ``init`` twice is a no-op for patches but updates the
    emitter configuration to the new values.
    """
    global _INITIALIZED

    if debug:
        logging.basicConfig(level=logging.DEBUG)
        logger.setLevel(logging.DEBUG)

    get_emitter().configure(
        base_url=base_url,
        api_key=api_key,
        workspace_id=workspace_id,
        debug=debug,
    )

    if auto_patch and not _INITIALIZED:
        _patch_openai()
        _patch_anthropic()
        try:
            from .integrations import auto_register_all

            auto_register_all()
        except Exception as exc:
            logger.debug("reflara: integration auto-register failed: %s", exc)
    _INITIALIZED = True


def health() -> dict[str, Any]:
    """Return a snapshot of emitter state.

    Useful for production monitoring and the dashboard trust badge::

        import reflara
        h = reflara.health()
        # → {"configured": True, "queue_depth": 0, "sent": 1248,
        #    "dropped": 0, "consecutive_failures": 0,
        #    "disk_buffered_events": 0, ...}
    """
    snap = get_emitter().get_health()
    return {
        "configured": snap.configured,
        "queue_depth": snap.queue_depth,
        "queue_capacity": snap.queue_capacity,
        "enqueued": snap.enqueued,
        "sent": snap.sent,
        "dropped": snap.dropped,
        "network_errors": snap.network_errors,
        "consecutive_failures": snap.consecutive_failures,
        "last_send_ms": snap.last_send_ms,
        "last_error": snap.last_error,
        "backoff_seconds": snap.backoff_seconds,
        "disk_buffered_bytes": snap.disk_buffered_bytes,
        "disk_buffered_events": snap.disk_buffered_events,
    }


def flush(timeout: float = 10.0) -> bool:
    """Block until in-flight events are shipped (or timeout).

    Returns True if the queue and on-disk buffer drained cleanly,
    False if the timeout fired. Use at end-of-process for CLI scripts
    or test teardown; not needed in long-running services (atexit
    handles it).
    """
    return get_emitter().flush(timeout=timeout)


def uninstall() -> None:
    """Restore every patched method to its pre-init original.

    Mostly useful in tests; production code rarely needs this.
    """
    global _INITIALIZED
    while _PATCHES:
        cls, name, original = _PATCHES.pop()
        try:
            setattr(cls, name, original)
        except Exception:
            pass
    _INITIALIZED = False


# ──────────────────────────────────────────────────────────────────────
# OpenAI
# ──────────────────────────────────────────────────────────────────────


def _patch_openai() -> None:
    try:
        from openai.resources.chat.completions import (  # type: ignore
            AsyncCompletions,
            Completions,
        )
    except Exception:
        # openai not installed or its layout changed — nothing to do.
        logger.debug("reflara: openai not detected; skipping patch")
        return

    _wrap_method(Completions, "create", _make_sync_openai_wrapper)
    _wrap_method(AsyncCompletions, "create", _make_async_openai_wrapper)
    logger.debug("reflara: patched openai")


def _make_sync_openai_wrapper(original: Callable[..., Any]) -> Callable[..., Any]:
    @functools.wraps(original)
    def wrapper(self: Any, *args: Any, **kwargs: Any) -> Any:
        ctx = _context.push_span()
        token = _context.set_current(ctx)
        started = time.time_ns()
        model_arg = kwargs.get("model", "unknown")
        get_emitter().emit(
            _events.llm_start(ctx, provider="openai", model=str(model_arg))
        )
        try:
            response = original(self, *args, **kwargs)
        except Exception as exc:
            _emit_error_and_end(
                ctx,
                started_at_ns=started,
                provider="openai",
                model=str(model_arg),
                prompt=_format_messages(kwargs.get("messages", [])),
                exc=exc,
            )
            _context.reset(token)
            raise
        try:
            _emit_openai_end(
                ctx,
                started_at_ns=started,
                model_arg=model_arg,
                messages=kwargs.get("messages", []),
                response=response,
            )
        finally:
            _context.reset(token)
        return response

    return wrapper


def _make_async_openai_wrapper(original: Callable[..., Any]) -> Callable[..., Any]:
    @functools.wraps(original)
    async def wrapper(self: Any, *args: Any, **kwargs: Any) -> Any:
        ctx = _context.push_span()
        token = _context.set_current(ctx)
        started = time.time_ns()
        model_arg = kwargs.get("model", "unknown")
        get_emitter().emit(
            _events.llm_start(ctx, provider="openai", model=str(model_arg))
        )
        try:
            response = await original(self, *args, **kwargs)
        except Exception as exc:
            _emit_error_and_end(
                ctx,
                started_at_ns=started,
                provider="openai",
                model=str(model_arg),
                prompt=_format_messages(kwargs.get("messages", [])),
                exc=exc,
            )
            _context.reset(token)
            raise
        try:
            _emit_openai_end(
                ctx,
                started_at_ns=started,
                model_arg=model_arg,
                messages=kwargs.get("messages", []),
                response=response,
            )
        finally:
            _context.reset(token)
        return response

    return wrapper


def _emit_openai_end(
    ctx: Any,
    *,
    started_at_ns: int,
    model_arg: Any,
    messages: list[Any],
    response: Any,
) -> None:
    prompt = _format_messages(messages)
    response_text = ""
    prompt_tokens = 0
    completion_tokens = 0
    finish_reason = "stop"
    model = str(model_arg)
    try:
        # Streaming responses are async iterators — we don't drain them
        # here because that would change user semantics. We emit the
        # start event with the requested model, and the caller can
        # observe chunks if they wire up `llm.chunk` themselves.
        if hasattr(response, "__aiter__") or hasattr(response, "__iter__") and not hasattr(
            response, "choices"
        ):
            # Best-effort: skip token/cost details for streaming, just
            # record the call boundary.
            pass
        else:
            model = getattr(response, "model", model)
            choices = getattr(response, "choices", None) or []
            if choices:
                message = getattr(choices[0], "message", None)
                if message is not None:
                    response_text = getattr(message, "content", "") or ""
                fr = getattr(choices[0], "finish_reason", None)
                if fr:
                    finish_reason = fr
            usage = getattr(response, "usage", None)
            if usage is not None:
                prompt_tokens = getattr(usage, "prompt_tokens", 0) or 0
                completion_tokens = getattr(usage, "completion_tokens", 0) or 0
    except Exception:
        # Never let trace formatting raise into user code.
        pass

    cost_usd = _pricing.estimate("openai", model, prompt_tokens, completion_tokens)
    get_emitter().emit(
        _events.llm_end(
            ctx,
            started_at_ns=started_at_ns,
            provider="openai",
            model=model,
            prompt=prompt,
            response=response_text,
            prompt_tokens=prompt_tokens,
            completion_tokens=completion_tokens,
            cost_usd=cost_usd,
            finish_reason=finish_reason,
        )
    )


# ──────────────────────────────────────────────────────────────────────
# Anthropic
# ──────────────────────────────────────────────────────────────────────


def _patch_anthropic() -> None:
    try:
        from anthropic.resources.messages import (  # type: ignore
            AsyncMessages,
            Messages,
        )
    except Exception:
        logger.debug("reflara: anthropic not detected; skipping patch")
        return

    _wrap_method(Messages, "create", _make_sync_anthropic_wrapper)
    _wrap_method(AsyncMessages, "create", _make_async_anthropic_wrapper)
    logger.debug("reflara: patched anthropic")


def _make_sync_anthropic_wrapper(original: Callable[..., Any]) -> Callable[..., Any]:
    @functools.wraps(original)
    def wrapper(self: Any, *args: Any, **kwargs: Any) -> Any:
        ctx = _context.push_span()
        token = _context.set_current(ctx)
        started = time.time_ns()
        model_arg = kwargs.get("model", "unknown")
        get_emitter().emit(
            _events.llm_start(ctx, provider="anthropic", model=str(model_arg))
        )
        try:
            response = original(self, *args, **kwargs)
        except Exception as exc:
            _emit_error_and_end(
                ctx,
                started_at_ns=started,
                provider="anthropic",
                model=str(model_arg),
                prompt=_format_messages(kwargs.get("messages", [])),
                exc=exc,
            )
            _context.reset(token)
            raise
        try:
            _emit_anthropic_end(
                ctx,
                started_at_ns=started,
                model_arg=model_arg,
                messages=kwargs.get("messages", []),
                response=response,
            )
        finally:
            _context.reset(token)
        return response

    return wrapper


def _make_async_anthropic_wrapper(original: Callable[..., Any]) -> Callable[..., Any]:
    @functools.wraps(original)
    async def wrapper(self: Any, *args: Any, **kwargs: Any) -> Any:
        ctx = _context.push_span()
        token = _context.set_current(ctx)
        started = time.time_ns()
        model_arg = kwargs.get("model", "unknown")
        get_emitter().emit(
            _events.llm_start(ctx, provider="anthropic", model=str(model_arg))
        )
        try:
            response = await original(self, *args, **kwargs)
        except Exception as exc:
            _emit_error_and_end(
                ctx,
                started_at_ns=started,
                provider="anthropic",
                model=str(model_arg),
                prompt=_format_messages(kwargs.get("messages", [])),
                exc=exc,
            )
            _context.reset(token)
            raise
        try:
            _emit_anthropic_end(
                ctx,
                started_at_ns=started,
                model_arg=model_arg,
                messages=kwargs.get("messages", []),
                response=response,
            )
        finally:
            _context.reset(token)
        return response

    return wrapper


def _emit_anthropic_end(
    ctx: Any,
    *,
    started_at_ns: int,
    model_arg: Any,
    messages: list[Any],
    response: Any,
) -> None:
    prompt = _format_messages(messages)
    response_text = ""
    prompt_tokens = 0
    completion_tokens = 0
    finish_reason = "stop"
    model = str(model_arg)
    try:
        model = getattr(response, "model", model)
        content_blocks = getattr(response, "content", None) or []
        if content_blocks:
            text_parts = []
            for block in content_blocks:
                t = getattr(block, "text", None)
                if t:
                    text_parts.append(t)
            response_text = "".join(text_parts)
        usage = getattr(response, "usage", None)
        if usage is not None:
            prompt_tokens = getattr(usage, "input_tokens", 0) or 0
            completion_tokens = getattr(usage, "output_tokens", 0) or 0
        sr = getattr(response, "stop_reason", None)
        if sr:
            # anthropic uses "end_turn"/"stop_sequence" — normalize to
            # the schema enum.
            finish_reason = (
                "stop"
                if sr in ("end_turn", "stop_sequence")
                else "length"
                if sr == "max_tokens"
                else "tool_use"
                if sr == "tool_use"
                else "stop"
            )
    except Exception:
        pass

    cost_usd = _pricing.estimate("anthropic", model, prompt_tokens, completion_tokens)
    get_emitter().emit(
        _events.llm_end(
            ctx,
            started_at_ns=started_at_ns,
            provider="anthropic",
            model=model,
            prompt=prompt,
            response=response_text,
            prompt_tokens=prompt_tokens,
            completion_tokens=completion_tokens,
            cost_usd=cost_usd,
            finish_reason=finish_reason,
        )
    )


# ──────────────────────────────────────────────────────────────────────
# Internals
# ──────────────────────────────────────────────────────────────────────


def _wrap_method(
    cls: type, name: str, make_wrapper: Callable[[Callable[..., Any]], Callable[..., Any]]
) -> None:
    original = cls.__dict__.get(name)
    if original is None:
        # Inherited or descriptor — fall back to attribute lookup.
        original = getattr(cls, name, None)
    if original is None:
        return
    if getattr(original, "__reflara_wrapped__", False):
        return
    wrapper = make_wrapper(original)
    setattr(wrapper, "__reflara_wrapped__", True)
    setattr(wrapper, "__reflara_original__", original)
    setattr(cls, name, wrapper)
    _PATCHES.append((cls, name, original))


def _emit_error_and_end(
    ctx: Any,
    *,
    started_at_ns: int,
    provider: str,
    model: str,
    prompt: str,
    exc: BaseException,
) -> None:
    """Emit an error event + an llm.end with status info.

    This is the boundary where exceptions get turned into events. We
    catch the traceback here so the frontend can render it without us
    having to ship a stack trace serializer everywhere.
    """
    try:
        tb = "".join(traceback.format_exception(type(exc), exc, exc.__traceback__))
    except Exception:
        tb = None

    get_emitter().emit(
        _events.error_event(
            ctx,
            error_type=type(exc).__name__,
            message=str(exc),
            stack_trace=tb,
        )
    )
    get_emitter().emit(
        _events.llm_end(
            ctx,
            started_at_ns=started_at_ns,
            provider=provider,
            model=model,
            prompt=prompt,
            response="",
            prompt_tokens=0,
            completion_tokens=0,
            cost_usd=0.0,
            finish_reason="error",
        )
    )


def _format_messages(messages: list[Any]) -> str:
    """Render a chat-completion ``messages`` list to a debug string.

    Used as the ``prompt`` field on llm events — kept short and safe.
    """
    if not messages:
        return ""
    parts: list[str] = []
    for msg in messages:
        if isinstance(msg, dict):
            role = msg.get("role", "user")
            content = msg.get("content", "")
            if isinstance(content, list):
                pieces: list[str] = []
                for block in content:
                    if isinstance(block, dict):
                        pieces.append(str(block.get("text") or block.get("content") or ""))
                    else:
                        pieces.append(str(block))
                content_str = " ".join(pieces)
            else:
                content_str = str(content)
            parts.append(f"[{role}] {content_str}")
        else:
            parts.append(str(msg))
    rendered = "\n".join(parts)
    return rendered[:4096]


# Suppress IDE "unused import" — sys is kept available for future
# stream handling.
_ = sys
