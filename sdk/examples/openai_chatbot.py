"""OpenAI chatbot with full Reflara tracing.

A minimal multi-turn chat loop. Every call to the OpenAI API is
automatically captured — prompt, response, tokens, cost, finish
reason, latency — without any extra instrumentation.

Run:
    export OPENAI_API_KEY=sk-...
    export REFLARA_API_KEY=nr_dev
    python openai_chatbot.py

Then open http://localhost:3000/runs and watch traces roll in.
"""

from __future__ import annotations

import asyncio
import os

import reflara
from openai import AsyncOpenAI


SYSTEM_PROMPT = (
    "You are a concise assistant. Answer in one or two short sentences."
)


@reflara.trace_agent(name="openai_chatbot")
async def chat(client: AsyncOpenAI, history: list[dict[str, str]], user_msg: str) -> str:
    """One conversational turn. Auto-traced as an LLM call inside the agent."""
    reflara.annotate("turn_index", len(history) // 2)
    history.append({"role": "user", "content": user_msg})
    resp = await client.chat.completions.create(
        model="gpt-4o-mini",
        messages=[{"role": "system", "content": SYSTEM_PROMPT}, *history],
        max_tokens=128,
    )
    answer = resp.choices[0].message.content or ""
    history.append({"role": "assistant", "content": answer})
    return answer


async def main() -> None:
    reflara.init(
        api_key=os.environ.get("REFLARA_API_KEY", "nr_dev"),
        base_url=os.environ.get("REFLARA_BASE_URL", "http://localhost:8000"),
        debug=True,
    )

    client = AsyncOpenAI()
    history: list[dict[str, str]] = []
    prompts = [
        "What is prompt caching?",
        "Give me a one-line use case.",
        "What's the biggest gotcha?",
    ]
    for p in prompts:
        print(f"\nuser: {p}")
        print(f"bot:  {await chat(client, history, p)}")

    # Optional: block until traces ship before exit (useful in CLIs).
    reflara.flush(timeout=5.0)


if __name__ == "__main__":
    asyncio.run(main())
