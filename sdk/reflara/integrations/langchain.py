"""LangChain integration via a global callback handler.

LangChain exposes a ``langchain_core.callbacks.BaseCallbackHandler``
contract that fires on every LLM call, chain step, tool invocation,
and retrieval inside a LangChain pipeline. We implement that contract
and register the handler on every newly-constructed chain via the
``callbacks`` global.

Usage::

    import reflara
    reflara.init(api_key="nr_xxx")
    # langchain is auto-detected if installed; nothing else needed.

    # Or explicit:
    from reflara.integrations.langchain import ReflaraCallbackHandler
    chain.invoke({"input": "..."}, config={"callbacks": [ReflaraCallbackHandler()]})

The handler maps LangChain's run_id / parent_run_id to Reflara
span_id / parent_span_id, so the resulting graph in the Replay Studio
mirrors the chain topology exactly.
"""

from __future__ import annotations

import logging
import time
from typing import Any
from uuid import UUID

from .. import _context, _events, _pricing
from .._emitter import get_emitter

logger = logging.getLogger("reflara")


def register() -> None:
    """Install the handler as a LangChain global callback.

    Raises ImportError if langchain isn't installed.
    """
    try:
        from langchain_core.tracers.context import register_configure_hook  # type: ignore
        from langchain_core.callbacks.manager import (  # type: ignore
            BaseCallbackManager,
        )
    except ImportError as exc:
        raise ImportError("langchain is not installed") from exc

    # The cleanest way to be "always-on" is to add ourselves to the
    # default callback list. We do that by setting an environment-style
    # configure hook that LangChain reads when constructing managers.
    handler = ReflaraCallbackHandler()
    register_configure_hook("NEUROROUTE", inheritable=True)
    _install_into_manager(BaseCallbackManager, handler)
    logger.debug("reflara: langchain handler installed")


def _install_into_manager(mgr_cls: Any, handler: Any) -> None:
    """Patch the manager constructor so every chain gets our handler.

    We override __init__ to append handler unless it's already there —
    this means user-supplied callbacks still run, we just join the list.
    """
    if getattr(mgr_cls, "__reflara_patched__", False):
        return
    original = mgr_cls.__init__

    def patched(self: Any, *args: Any, **kwargs: Any) -> None:
        original(self, *args, **kwargs)
        try:
            if not any(isinstance(h, ReflaraCallbackHandler) for h in self.handlers):
                self.add_handler(handler, inherit=True)
        except Exception:
            pass

    mgr_cls.__init__ = patched
    mgr_cls.__reflara_patched__ = True


class ReflaraCallbackHandler:
    """LangChain BaseCallbackHandler that emits Reflara events.

    All ``on_*`` methods are intentionally permissive about their
    payloads — LangChain's contract has evolved across versions, so we
    use ``getattr`` rather than typed access.
    """

    # We don't inherit from BaseCallbackHandler so we don't add a hard
    # langchain dependency at module-import time. LangChain duck-types
    # callback handlers anyway.

    raise_error = False  # never let our errors bubble into user code
    run_inline = False  # tracing should not block chain execution

    # The set of attributes LangChain probes to decide which event
    # types to forward. We list everything we handle.
    ignore_llm = False
    ignore_chain = False
    ignore_agent = False
    ignore_retriever = False
    ignore_chat_model = False

    # ── LLM events ──────────────────────────────────────────────────

    def on_llm_start(
        self,
        serialized: dict[str, Any],
        prompts: list[str],
        *,
        run_id: UUID,
        parent_run_id: UUID | None = None,
        **kwargs: Any,
    ) -> None:
        ctx = self._ctx_for(run_id, parent_run_id)
        provider, model = _model_from_serialized(serialized)
        self._mark_start(run_id, time.time_ns(), provider=provider, model=model)
        get_emitter().emit(_events.llm_start(ctx, provider=provider, model=model))

    on_chat_model_start = on_llm_start

    def on_llm_end(
        self,
        response: Any,
        *,
        run_id: UUID,
        parent_run_id: UUID | None = None,
        **kwargs: Any,
    ) -> None:
        ctx = self._ctx_for(run_id, parent_run_id)
        start_info = self._starts.pop(run_id, None)
        started = start_info["started_at_ns"] if start_info else time.time_ns()
        provider = (start_info or {}).get("provider", "unknown")
        model = (start_info or {}).get("model", "unknown")

        prompt_tokens = 0
        completion_tokens = 0
        try:
            usage = getattr(response, "llm_output", {}) or {}
            token_usage = usage.get("token_usage") or usage.get("usage") or {}
            prompt_tokens = (
                token_usage.get("prompt_tokens")
                or token_usage.get("input_tokens")
                or 0
            )
            completion_tokens = (
                token_usage.get("completion_tokens")
                or token_usage.get("output_tokens")
                or 0
            )
        except Exception:
            pass

        response_text = ""
        try:
            generations = getattr(response, "generations", []) or []
            if generations and generations[0]:
                gen = generations[0][0]
                response_text = getattr(gen, "text", "") or _extract_message_text(gen)
        except Exception:
            pass

        cost_usd = _pricing.estimate(provider, model, prompt_tokens, completion_tokens)
        get_emitter().emit(
            _events.llm_end(
                ctx,
                started_at_ns=started,
                provider=provider,
                model=model,
                prompt="",
                response=response_text,
                prompt_tokens=prompt_tokens,
                completion_tokens=completion_tokens,
                cost_usd=cost_usd,
            )
        )

    def on_llm_error(
        self,
        error: BaseException,
        *,
        run_id: UUID,
        parent_run_id: UUID | None = None,
        **kwargs: Any,
    ) -> None:
        ctx = self._ctx_for(run_id, parent_run_id)
        get_emitter().emit(
            _events.error_event(
                ctx, error_type=type(error).__name__, message=str(error)
            )
        )

    # ── chain / agent events ────────────────────────────────────────

    def on_chain_start(
        self,
        serialized: dict[str, Any],
        inputs: dict[str, Any],
        *,
        run_id: UUID,
        parent_run_id: UUID | None = None,
        **kwargs: Any,
    ) -> None:
        ctx = self._ctx_for(run_id, parent_run_id)
        name = _name_from_serialized(serialized, default="chain")
        self._mark_start(run_id, time.time_ns(), kind="chain", name=name)
        if parent_run_id is None and _context.current() is None:
            # This is the root chain — promote to agent.start.
            root_ctx = _context.TraceContext(agent_name=name)
            self._roots[run_id] = root_ctx
            _context.set_current(root_ctx)
            get_emitter().emit(_events.agent_start(root_ctx, name))
        else:
            get_emitter().emit(_events.tool_start(ctx, name))

    def on_chain_end(
        self,
        outputs: dict[str, Any],
        *,
        run_id: UUID,
        parent_run_id: UUID | None = None,
        **kwargs: Any,
    ) -> None:
        ctx = self._ctx_for(run_id, parent_run_id)
        info = self._starts.pop(run_id, None)
        started = info["started_at_ns"] if info else time.time_ns()
        name = (info or {}).get("name", "chain")
        if run_id in self._roots:
            root = self._roots.pop(run_id)
            get_emitter().emit(
                _events.agent_end(root, started_at_ns=started, status="success")
            )
        else:
            get_emitter().emit(
                _events.tool_end(ctx, tool_name=name, started_at_ns=started)
            )

    def on_chain_error(
        self,
        error: BaseException,
        *,
        run_id: UUID,
        parent_run_id: UUID | None = None,
        **kwargs: Any,
    ) -> None:
        ctx = self._ctx_for(run_id, parent_run_id)
        get_emitter().emit(
            _events.error_event(
                ctx, error_type=type(error).__name__, message=str(error)
            )
        )

    # ── tool events ─────────────────────────────────────────────────

    def on_tool_start(
        self,
        serialized: dict[str, Any],
        input_str: str,
        *,
        run_id: UUID,
        parent_run_id: UUID | None = None,
        **kwargs: Any,
    ) -> None:
        ctx = self._ctx_for(run_id, parent_run_id)
        name = _name_from_serialized(serialized, default="tool")
        self._mark_start(run_id, time.time_ns(), kind="tool", name=name)
        get_emitter().emit(_events.tool_start(ctx, name, {"input": input_str[:1024]}))

    def on_tool_end(
        self,
        output: str,
        *,
        run_id: UUID,
        parent_run_id: UUID | None = None,
        **kwargs: Any,
    ) -> None:
        ctx = self._ctx_for(run_id, parent_run_id)
        info = self._starts.pop(run_id, None)
        started = info["started_at_ns"] if info else time.time_ns()
        name = (info or {}).get("name", "tool")
        get_emitter().emit(
            _events.tool_end(
                ctx,
                tool_name=name,
                started_at_ns=started,
                output={"result": str(output)[:1024]},
            )
        )

    def on_tool_error(
        self,
        error: BaseException,
        *,
        run_id: UUID,
        parent_run_id: UUID | None = None,
        **kwargs: Any,
    ) -> None:
        ctx = self._ctx_for(run_id, parent_run_id)
        info = self._starts.pop(run_id, None)
        started = info["started_at_ns"] if info else time.time_ns()
        name = (info or {}).get("name", "tool")
        get_emitter().emit(
            _events.error_event(
                ctx, error_type=type(error).__name__, message=str(error)
            )
        )
        get_emitter().emit(
            _events.tool_end(
                ctx,
                tool_name=name,
                started_at_ns=started,
                status="failed",
                error=str(error),
            )
        )

    # ── retriever events ────────────────────────────────────────────

    def on_retriever_start(
        self,
        serialized: dict[str, Any],
        query: str,
        *,
        run_id: UUID,
        parent_run_id: UUID | None = None,
        **kwargs: Any,
    ) -> None:
        ctx = self._ctx_for(run_id, parent_run_id)
        self._mark_start(run_id, time.time_ns(), kind="retrieval", name=query[:128])
        get_emitter().emit(
            _events.base_event(
                "retrieval.start",
                trace_id=ctx.trace_id,
                span_id=ctx.span_id,
                parent_span_id=ctx.parent_span_id,
                query=query[:1024],
            )
        )

    def on_retriever_end(
        self,
        documents: list[Any],
        *,
        run_id: UUID,
        parent_run_id: UUID | None = None,
        **kwargs: Any,
    ) -> None:
        ctx = self._ctx_for(run_id, parent_run_id)
        info = self._starts.pop(run_id, None)
        started = info["started_at_ns"] if info else time.time_ns()
        chunks = []
        for doc in (documents or [])[:8]:
            text = getattr(doc, "page_content", None) or str(doc)
            chunks.append(
                {
                    "score": getattr(doc, "metadata", {}).get("score", 0.0),
                    "text": str(text)[:512],
                    "metadata": getattr(doc, "metadata", {}),
                }
            )
        latency_ns = time.time_ns() - started
        get_emitter().emit(
            _events.base_event(
                "retrieval.end",
                trace_id=ctx.trace_id,
                span_id=ctx.span_id,
                parent_span_id=ctx.parent_span_id,
                duration_ns=latency_ns,
                query=(info or {}).get("name", ""),
                chunks_count=len(documents or []),
                latency_ms=latency_ns // 1_000_000,
                chunks=chunks,
            )
        )

    def on_retriever_error(
        self,
        error: BaseException,
        *,
        run_id: UUID,
        parent_run_id: UUID | None = None,
        **kwargs: Any,
    ) -> None:
        ctx = self._ctx_for(run_id, parent_run_id)
        get_emitter().emit(
            _events.error_event(
                ctx, error_type=type(error).__name__, message=str(error)
            )
        )

    # ── plumbing ────────────────────────────────────────────────────

    def __init__(self) -> None:
        # Map run_id -> trace_context, so child runs find their parent.
        self._spans: dict[UUID, _context.TraceContext] = {}
        # Per-run start metadata so we know how to close the span.
        self._starts: dict[UUID, dict[str, Any]] = {}
        # Track root-level chains so we close the agent.* envelope.
        self._roots: dict[UUID, _context.TraceContext] = {}

    def _ctx_for(self, run_id: UUID, parent_run_id: UUID | None) -> _context.TraceContext:
        if run_id in self._spans:
            return self._spans[run_id]
        parent = self._spans.get(parent_run_id) if parent_run_id else _context.current()
        ctx = _context.push_span(parent)
        self._spans[run_id] = ctx
        return ctx

    def _mark_start(self, run_id: UUID, ts: int, **info: Any) -> None:
        info["started_at_ns"] = ts
        self._starts[run_id] = info


def _model_from_serialized(serialized: dict[str, Any] | None) -> tuple[str, str]:
    """Best-effort guess of (provider, model) from LangChain's serialized form."""
    if not serialized:
        return ("unknown", "unknown")
    name = serialized.get("name") or serialized.get("id") or []
    if isinstance(name, list):
        name = ".".join(str(p) for p in name).lower()
    else:
        name = str(name).lower()
    provider = "unknown"
    for known in ("openai", "anthropic", "gemini", "groq", "ollama"):
        if known in name:
            provider = known
            break
    kwargs = serialized.get("kwargs") or {}
    model = (
        kwargs.get("model")
        or kwargs.get("model_name")
        or kwargs.get("model_id")
        or "unknown"
    )
    return (provider, str(model))


def _name_from_serialized(serialized: dict[str, Any] | None, *, default: str) -> str:
    if not serialized:
        return default
    name = serialized.get("name") or serialized.get("id") or default
    if isinstance(name, list):
        return name[-1] if name else default
    return str(name)


def _extract_message_text(gen: Any) -> str:
    msg = getattr(gen, "message", None)
    if msg is None:
        return ""
    content = getattr(msg, "content", "")
    if isinstance(content, list):
        return " ".join(
            str(getattr(b, "text", b)) for b in content if b is not None
        )
    return str(content)
