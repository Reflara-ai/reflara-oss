"""Reflara Python SDK.

Two lines and every LLM call in your code is traced and replayable in
the Reflara dashboard::

    import reflara
    reflara.init(api_key="nr_xxx")

That single call patches every supported LLM SDK that's importable —
OpenAI, Anthropic, LangChain, LangGraph, litellm, PydanticAI — and
sets up a non-blocking background pipeline that streams trace events
to Reflara. Your code runs at full speed.

Optional decorators for fine control::

    @reflara.trace_agent(name="support")
    async def support_agent(query: str): ...

    @reflara.trace_step("retrieval", kind="retrieval")
    async def retrieve(q: str): ...

    reflara.annotate("user_id", "u_42")

For lower-level access (the routing API, run handles, etc.) use the
explicit ``reflara.Client``::

    async with reflara.Client("http://localhost:8000", api_key="...") as c:
        decision = await c.route(...)
"""

from .auto_patch import flush, health, init, uninstall
from .client import ReflaraClient as Client
from .decorators import annotate, trace, trace_agent, trace_step
from .types import (
    HealthStatus,
    ProviderCandidate,
    ProviderObservation,
    RouteDecision,
    RouteRequest,
    RunHandle,
    RuntimeEvent,
    RuntimeEventKind,
    TraceSpan,
)

__version__ = "0.2.0"
__all__ = [
    "init",
    "uninstall",
    "flush",
    "health",
    "trace_agent",
    "trace_step",
    "annotate",
    "Client",
    "trace",
    "HealthStatus",
    "ProviderCandidate",
    "ProviderObservation",
    "RouteDecision",
    "RouteRequest",
    "RunHandle",
    "RuntimeEvent",
    "RuntimeEventKind",
    "TraceSpan",
]
