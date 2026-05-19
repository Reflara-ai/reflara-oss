"""Quickstart: two lines and you're traced.

Set ``REFLARA_API_KEY`` in your environment and (optionally) your provider
key. Run this script — the trace will appear in the dashboard within a
second.
"""

import asyncio
import os

import reflara


async def main() -> None:
    reflara.init(
        api_key=os.environ.get("REFLARA_API_KEY", "nr_dev"),
        base_url=os.environ.get("REFLARA_BASE_URL", "http://localhost:8000"),
        debug=True,
    )

    # Auto-patched call — no extra code needed.
    try:
        from openai import AsyncOpenAI
    except ImportError:
        print("Install openai (pip install openai) to run this example.")
        return

    client = AsyncOpenAI()
    resp = await client.chat.completions.create(
        model="gpt-4o-mini",
        messages=[{"role": "user", "content": "Say 'hello traceable world'"}],
        max_tokens=20,
    )
    print(resp.choices[0].message.content)


if __name__ == "__main__":
    asyncio.run(main())
