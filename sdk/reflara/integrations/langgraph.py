"""LangGraph integration.

LangGraph is built on top of LangChain, so most of the heavy lifting
happens automatically when the LangChain callback handler is
installed. What LangGraph adds on top is per-node state transitions
that are first-class: when graph node A finishes and B is scheduled,
that's a tool/agent boundary in the trace.

We register an additional ``orchestration.decision`` event whenever
the graph picks the next node to run, so users can see *why* the
graph went one way versus another.

Public surface:
    register() — install the hooks (idempotent)
"""

from __future__ import annotations

import logging
from typing import Any

from .. import _context, _events
from .._emitter import get_emitter

logger = logging.getLogger("reflara")


def register() -> None:
    """Add Reflara decision events on LangGraph node transitions."""
    try:
        import langgraph  # noqa: F401 — presence check only
    except ImportError as exc:
        raise ImportError("langgraph is not installed") from exc

    # Ensure the LangChain integration is loaded too — LangGraph's
    # underlying execution model uses LangChain callbacks, so without
    # that we'd miss LLM/tool events inside graph nodes.
    try:
        from . import langchain as _lc

        try:
            _lc.register()
        except Exception:
            # Already registered or langchain version skew — ignore.
            pass
    except ImportError:
        pass

    _patch_node_dispatch()
    logger.debug("reflara: langgraph hooks registered")


def _patch_node_dispatch() -> None:
    """Wrap LangGraph's node-selection step to emit a decision event."""
    try:
        from langgraph.pregel import Pregel  # type: ignore
    except Exception:
        # Older / newer versions may not expose Pregel — skip silently.
        return

    if getattr(Pregel, "__reflara_patched__", False):
        return

    if not hasattr(Pregel, "_first") and not hasattr(Pregel, "stream"):
        return

    # We hook the public ``stream`` method since it's the most stable
    # entry point across langgraph versions. For each tick, we look
    # at which channel/node fired and emit an orchestration.decision.
    original_stream = Pregel.stream

    def stream(self: Any, *args: Any, **kwargs: Any) -> Any:
        for value in original_stream(self, *args, **kwargs):
            try:
                ctx = _context.current()
                if ctx is not None and isinstance(value, dict):
                    keys = list(value.keys())
                    if keys:
                        get_emitter().emit(
                            _events.base_event(
                                "orchestration.decision",
                                trace_id=ctx.trace_id,
                                span_id=ctx.span_id,
                                parent_span_id=ctx.parent_span_id,
                                decision=f"advance_to:{keys[0]}",
                                context={"next_nodes": keys},
                            )
                        )
            except Exception:
                pass
            yield value

    Pregel.stream = stream
    Pregel.__reflara_patched__ = True
