"""Failure replay demo — generates a retry storm + cascading failure.

This example is intentionally pathological. It produces a trace that
showcases every shock the Replay Studio is designed to surface:

  - LLM call returns 5xx repeatedly
  - SDK retries with exponential backoff (5+ retries in <10s → storm)
  - Eventual fallback to a different provider
  - The fallback succeeds but the agent.end status is still "failed"
    because the tool downstream couldn't recover

Run:
    export REFLARA_API_KEY=nr_dev
    python failure_replay.py

Open http://localhost:3000/runs — the resulting trace lands on the
list with a red border, the Replay Studio replays the storm
visually, and the Insights page flags it as `retry_storm` and
`provider_degradation`.
"""

from __future__ import annotations

import asyncio
import os
import random

import reflara


class _FlakyProvider:
    """Stand-in for a real LLM client that fails for the first N calls."""

    def __init__(self, fail_count: int) -> None:
        self.remaining_failures = fail_count
        self.calls = 0

    async def complete(self, prompt: str) -> str:
        self.calls += 1
        await asyncio.sleep(0.05 + random.random() * 0.1)
        if self.remaining_failures > 0:
            self.remaining_failures -= 1
            raise TimeoutError(f"upstream timeout (call #{self.calls})")
        return f"OK after {self.calls} attempts: {prompt[:32]}"


async def call_with_retries(
    provider: _FlakyProvider,
    prompt: str,
    max_attempts: int = 7,
) -> str:
    """Manual retry loop — emits retry events that the Studio visualizes."""
    last_exc: Exception | None = None
    for attempt in range(max_attempts):
        try:
            return await provider.complete(prompt)
        except Exception as exc:
            last_exc = exc
            # Hand-rolled retry event so the Studio can render the storm.
            ctx = reflara._context.current()  # type: ignore[attr-defined]
            if ctx is not None:
                reflara._emitter.get_emitter().emit(  # type: ignore[attr-defined]
                    reflara._events.retry_event(  # type: ignore[attr-defined]
                        ctx,
                        attempt=attempt + 1,
                        max_attempts=max_attempts,
                        backoff_ms=int(200 * (2 ** attempt)),
                        reason=type(exc).__name__,
                    )
                )
            # Tight inner backoff — this is what creates the "storm".
            await asyncio.sleep(0.05 * (2 ** min(attempt, 4)))
    assert last_exc is not None
    raise last_exc


@reflara.trace_step("call_tool")
async def call_tool(arg: str) -> str:
    """Downstream tool that fails when the prompt didn't actually arrive."""
    if not arg.startswith("OK"):
        raise RuntimeError("tool received malformed prompt")
    return f"tool-result({arg[:24]})"


@reflara.trace_agent(name="flaky_research_agent")
async def run() -> str:
    primary = _FlakyProvider(fail_count=8)
    secondary = _FlakyProvider(fail_count=0)

    prompt = "Summarize Anthropic's prompt caching docs."

    try:
        answer = await call_with_retries(primary, prompt, max_attempts=6)
    except Exception:
        # Failover — emit a provider.switch event so the Studio shows the
        # cinematic handoff between providers.
        ctx = reflara._context.current()  # type: ignore[attr-defined]
        if ctx is not None:
            reflara._emitter.get_emitter().emit(  # type: ignore[attr-defined]
                reflara._events.provider_switch(  # type: ignore[attr-defined]
                    ctx,
                    from_provider="anthropic",
                    to_provider="openai",
                    reason="circuit_breaker",
                )
            )
        answer = await call_with_retries(secondary, prompt, max_attempts=3)

    # The tool downstream sees malformed data — the agent ends "failed"
    # even though the LLM eventually succeeded.
    return await call_tool(answer.replace("OK", "ERR"))


async def main() -> None:
    reflara.init(
        api_key=os.environ.get("REFLARA_API_KEY", "nr_dev"),
        base_url=os.environ.get("REFLARA_BASE_URL", "http://localhost:8000"),
        debug=True,
    )
    try:
        result = await run()
        print("result:", result)
    except Exception as exc:
        print("failed:", exc)
    reflara.flush(timeout=5.0)


if __name__ == "__main__":
    asyncio.run(main())
