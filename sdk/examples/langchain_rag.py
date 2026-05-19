"""LangChain RAG pipeline with Reflara tracing.

A small RAG agent: in-memory document store, embedding-free
similarity by keyword overlap (so the example has no extra deps),
LLM synthesis, optional reformulation step.

Because LangChain emits callbacks for every chain/llm/tool/retriever
boundary and Reflara auto-registers a callback handler, the whole
pipeline shows up as a faithful execution graph in the Replay Studio:

    chain → retrieval (3 docs) → LLM (gpt-4o-mini) → output

Run:
    pip install reflara langchain-core langchain-openai
    export OPENAI_API_KEY=sk-...
    export REFLARA_API_KEY=nr_dev
    python langchain_rag.py
"""

from __future__ import annotations

import asyncio
import os
from typing import Any

import reflara


KNOWLEDGE = [
    "Anthropic Claude prompt caching reduces costs by up to 90% on cached prefix tokens.",
    "Cached prefixes must be at least 1024 tokens; smaller blocks are not cached.",
    "Cache writes cost 1.25x base input price; reads cost 0.1x base input price.",
    "Cache TTL is 5 minutes by default; can be extended to 1 hour with beta header.",
    "Prompt caching works for tools, system prompts, and messages — each is a separate cache breakpoint.",
]


@reflara.trace_step("retrieve_docs", kind="retrieval")
def retrieve(query: str, k: int = 3) -> list[str]:
    """Tiny keyword-overlap retriever — replace with your vector store."""
    q_tokens = set(query.lower().split())
    scored = []
    for doc in KNOWLEDGE:
        doc_tokens = set(doc.lower().split())
        score = len(q_tokens & doc_tokens)
        scored.append((score, doc))
    scored.sort(key=lambda x: x[0], reverse=True)
    return [d for _, d in scored[:k]]


async def main() -> None:
    reflara.init(
        api_key=os.environ.get("REFLARA_API_KEY", "nr_dev"),
        base_url=os.environ.get("REFLARA_BASE_URL", "http://localhost:8000"),
        debug=True,
    )

    # langchain is optional — skip cleanly if it isn't installed.
    try:
        from langchain_core.prompts import ChatPromptTemplate
        from langchain_openai import ChatOpenAI
    except ImportError:
        print(
            "Install langchain to run this example:\n"
            "    pip install langchain-core langchain-openai"
        )
        return

    llm = ChatOpenAI(model="gpt-4o-mini", temperature=0.2)
    prompt = ChatPromptTemplate.from_messages(
        [
            ("system", "Answer using only the provided context. Cite by [n]."),
            ("user", "Question: {q}\n\nContext:\n{ctx}"),
        ]
    )
    chain = prompt | llm

    question = "What's the minimum prefix size for Claude prompt caching?"
    docs = retrieve(question)
    context = "\n".join(f"[{i + 1}] {d}" for i, d in enumerate(docs))

    reflara.annotate("question", question)
    reflara.annotate("doc_count", len(docs))

    result: Any = await chain.ainvoke({"q": question, "ctx": context})
    print(getattr(result, "content", result))

    reflara.flush(timeout=5.0)


if __name__ == "__main__":
    asyncio.run(main())
