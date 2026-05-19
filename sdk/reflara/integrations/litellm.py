"""litellm integration via its callback contract.

litellm is a universal LLM shim — patching it captures every call to
every model going through any of its 100+ supported providers in one
shot. This is the cheapest distribution win we have.

Public surface:
    register() — install the callback (idempotent)

litellm's contract is: ``litellm.callbacks.append(handler)`` where
handler is either a ``litellm.integrations.custom_logger.CustomLogger``
subclass or a function. We use the class form because it gives us
distinct hooks for success/failure and pre/post call.
"""

from __future__ import annotations

import logging
import time
from typing import Any

from .. import _context, _events, _pricing
from .._emitter import get_emitter

logger = logging.getLogger("reflara")


def register() -> None:
    """Append the Reflara logger to litellm's callback chain."""
    try:
        import litellm  # type: ignore
        from litellm.integrations.custom_logger import CustomLogger  # type: ignore
    except ImportError as exc:
        raise ImportError("litellm is not installed") from exc

    class ReflaraLogger(CustomLogger):  # type: ignore[misc]
        def log_pre_api_call(
            self, model: str, messages: list[Any], kwargs: dict[str, Any]
        ) -> None:
            # We can't open a span here because litellm doesn't pass
            # any per-call identifier — instead we wait for the
            # success/failure hook and emit a self-contained
            # llm.start/end pair using the timing info it provides.
            return

        def log_success_event(
            self,
            kwargs: dict[str, Any],
            response_obj: Any,
            start_time: Any,
            end_time: Any,
        ) -> None:
            _emit_completed(kwargs, response_obj, start_time, end_time, error=None)

        def log_failure_event(
            self,
            kwargs: dict[str, Any],
            response_obj: Any,
            start_time: Any,
            end_time: Any,
        ) -> None:
            err = kwargs.get("exception") or response_obj
            _emit_completed(
                kwargs, response_obj, start_time, end_time, error=str(err) if err else None
            )

        # Async equivalents — litellm calls these for async clients.
        async def async_log_success_event(
            self, kwargs: dict[str, Any], response_obj: Any, start_time: Any, end_time: Any
        ) -> None:
            _emit_completed(kwargs, response_obj, start_time, end_time, error=None)

        async def async_log_failure_event(
            self, kwargs: dict[str, Any], response_obj: Any, start_time: Any, end_time: Any
        ) -> None:
            err = kwargs.get("exception") or response_obj
            _emit_completed(
                kwargs, response_obj, start_time, end_time, error=str(err) if err else None
            )

    handler = ReflaraLogger()
    if not any(isinstance(c, ReflaraLogger) for c in litellm.callbacks):
        litellm.callbacks.append(handler)
    logger.debug("reflara: litellm callback registered")


def _emit_completed(
    kwargs: dict[str, Any],
    response: Any,
    start_time: Any,
    end_time: Any,
    *,
    error: str | None,
) -> None:
    """Emit a paired llm.start/end (and error if applicable) for one call."""
    ctx = _context.push_span()
    started_at_ns = _to_ns(start_time)
    ended_at_ns = _to_ns(end_time)
    if started_at_ns == 0:
        started_at_ns = time.time_ns() - max(1, ended_at_ns - started_at_ns)

    model = str(kwargs.get("model", "unknown"))
    provider = _provider_for(model)
    get_emitter().emit(_events.llm_start(ctx, provider=provider, model=model))

    if error:
        get_emitter().emit(
            _events.error_event(ctx, error_type="LiteLLMError", message=error)
        )

    prompt_tokens = 0
    completion_tokens = 0
    response_text = ""
    try:
        usage = getattr(response, "usage", None) or {}
        prompt_tokens = (
            getattr(usage, "prompt_tokens", None)
            or (usage.get("prompt_tokens") if isinstance(usage, dict) else 0)
            or 0
        )
        completion_tokens = (
            getattr(usage, "completion_tokens", None)
            or (usage.get("completion_tokens") if isinstance(usage, dict) else 0)
            or 0
        )
        choices = getattr(response, "choices", None) or []
        if choices:
            msg = getattr(choices[0], "message", None)
            if msg is not None:
                response_text = getattr(msg, "content", "") or ""
    except Exception:
        pass

    cost_usd = _pricing.estimate(provider, model, prompt_tokens, completion_tokens)
    # Override duration to use the boundaries litellm reports.
    get_emitter().emit(
        {
            **_events.llm_end(
                ctx,
                started_at_ns=started_at_ns,
                provider=provider,
                model=model,
                prompt=_format_messages(kwargs.get("messages", [])),
                response=response_text,
                prompt_tokens=prompt_tokens,
                completion_tokens=completion_tokens,
                cost_usd=cost_usd,
                finish_reason="error" if error else "stop",
            ),
            "timestamp_ns": ended_at_ns,
            "duration_ns": max(0, ended_at_ns - started_at_ns),
        }
    )


def _to_ns(value: Any) -> int:
    """Best-effort: convert a datetime / float / int to ns since epoch."""
    if value is None:
        return 0
    if isinstance(value, (int, float)):
        # litellm sometimes uses seconds-since-epoch floats.
        return int(value * 1_000_000_000)
    try:
        import datetime as _dt

        if isinstance(value, _dt.datetime):
            return int(value.timestamp() * 1_000_000_000)
    except Exception:
        pass
    return 0


def _provider_for(model: str) -> str:
    """Map a litellm model name (e.g. "anthropic/claude-...") to provider."""
    if "/" in model:
        prefix = model.split("/", 1)[0].lower()
        if prefix in ("openai", "anthropic", "gemini", "groq", "ollama", "openrouter"):
            return prefix
    lower = model.lower()
    if "gpt" in lower or "o1-" in lower:
        return "openai"
    if "claude" in lower:
        return "anthropic"
    if "gemini" in lower:
        return "gemini"
    if "llama" in lower or "mixtral" in lower:
        return "groq"
    return "unknown"


def _format_messages(messages: list[Any]) -> str:
    if not messages:
        return ""
    parts: list[str] = []
    for m in messages:
        if isinstance(m, dict):
            parts.append(f"[{m.get('role', 'user')}] {m.get('content', '')}")
        else:
            parts.append(str(m))
    return "\n".join(str(p) for p in parts)[:4096]
