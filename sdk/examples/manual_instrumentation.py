"""Manual instrumentation: decorators + annotations.

For code you own and want a clean span tree for. The decorators play
nicely with the auto-patcher — call them in the same process and the
inner LLM calls roll up under your @trace_agent root automatically.
"""

import asyncio
import os
import random

import reflara


@reflara.trace_step("retrieval", kind="retrieval")
async def retrieve(query: str) -> list[str]:
    await asyncio.sleep(0.05)
    return [f"doc#{i} about {query}" for i in range(3)]


@reflara.trace_step("call_llm")
async def call_llm(prompt: str) -> str:
    await asyncio.sleep(0.1)
    if random.random() < 0.1:
        raise RuntimeError("simulated LLM failure")
    return f"answer({prompt[:40]})"


@reflara.trace_agent(name="research_agent")
async def research_agent(question: str) -> str:
    reflara.annotate("question_length", len(question))
    docs = await retrieve(question)
    prompt = question + "\n" + "\n".join(docs)
    return await call_llm(prompt)


async def main() -> None:
    reflara.init(
        api_key=os.environ.get("REFLARA_API_KEY", "nr_dev"),
        base_url=os.environ.get("REFLARA_BASE_URL", "http://localhost:8000"),
        debug=True,
    )
    print(await research_agent("How does prompt caching work in Claude 4.7?"))


if __name__ == "__main__":
    asyncio.run(main())
