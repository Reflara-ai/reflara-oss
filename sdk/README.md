# reflara

**The runtime debugger for AI agents.**

Two lines of code and every LLM call, tool call, retry, and memory mutation in
your agent is captured, replayable, and shareable in the Reflara dashboard —
like Chrome DevTools, but for AI.

```python
import reflara
reflara.init(api_key="nr_xxx")
```

That's it. Every supported LLM SDK importable in your process is auto-patched.
Your code runs at full speed; tracing happens in a background thread.

---

## Install

```bash
pip install reflara
```

Optional extras enable explicit integrations (only needed if you want
type-checked imports — auto-detection always works at runtime):

```bash
pip install "reflara[openai]"          # OpenAI
pip install "reflara[anthropic]"       # Anthropic
pip install "reflara[langchain]"       # LangChain
pip install "reflara[langgraph]"       # LangGraph
pip install "reflara[litellm]"         # litellm (catches ~100 providers in one shim)
pip install "reflara[pydantic-ai]"     # PydanticAI
pip install "reflara[all]"             # everything
```

## Quickstart

### OpenAI

```python
import reflara
from openai import AsyncOpenAI

reflara.init(api_key="nr_xxx")

client = AsyncOpenAI()
response = await client.chat.completions.create(
    model="gpt-4o",
    messages=[{"role": "user", "content": "Hello!"}],
)
# ✓ Captured: provider, model, prompt, response, tokens, cost, latency
```

### Anthropic

```python
import reflara
from anthropic import Anthropic

reflara.init(api_key="nr_xxx")

client = Anthropic()
client.messages.create(
    model="claude-opus-4-7",
    max_tokens=512,
    messages=[{"role": "user", "content": "Plan my day."}],
)
```

### LangChain / LangGraph

```python
import reflara
reflara.init(api_key="nr_xxx")

# Every chain.invoke / .astream / graph run is captured automatically.
# Chain topology, retriever results, tool calls, and LLM hops all show
# up in the Replay Studio with their original parent/child structure.
```

### litellm (one shim, every provider)

```python
import reflara, litellm
reflara.init(api_key="nr_xxx")

resp = litellm.completion(
    model="anthropic/claude-3-5-sonnet-latest",
    messages=[{"role": "user", "content": "Hi"}],
)
```

### PydanticAI

```python
import reflara
from pydantic_ai import Agent

reflara.init(api_key="nr_xxx")
agent = Agent("openai:gpt-4o", system_prompt="You are concise.")
await agent.run("What is 2 + 2?")
```

## Manual instrumentation

For the agents you control directly, the decorators give you a clean span tree:

```python
import reflara

@reflara.trace_agent(name="support")
async def support_agent(query: str):
    docs = await retrieve(query)
    return await llm.acomplete(prompt=build_prompt(query, docs))

@reflara.trace_step("retrieval", kind="retrieval")
async def retrieve(q: str): ...

@reflara.trace_step("send_slack")
async def send_slack(msg: str): ...

# Optional: attach arbitrary metadata to the current trace.
reflara.annotate("user_id", user.id)
reflara.annotate("experiment", "prompt-v2")
```

## Performance

The tracing pipeline is engineered to be invisible to your hot path:

- `reflara.init()` cost: **< 10 ms** (one-time monkey-patch)
- Per-call overhead: **< 1 ms** (event enqueue, no I/O on caller thread)
- HTTP shipping: dedicated background thread with its own event loop; never
  blocks user code, fails closed if the backend is unreachable
- Bounded queue (10k events) with oldest-drop semantics on overflow

## Configuration

```python
reflara.init(
    api_key="nr_xxx",
    base_url="https://api.reflara.dev",     # default
    workspace_id="ws_abc",                   # optional; inferred otherwise
    debug=False,                             # verbose logs
    auto_patch=True,                         # turn off to instrument manually
)
```

Environment variables `REFLARA_API_KEY` and `REFLARA_BASE_URL` are accepted
by `init()` when the corresponding argument is omitted (coming soon).

## Self-hosting

Point `base_url` at your own ingest URL. The wire format is the canonical
event schema defined in [`packages/execution-types/`](../packages/execution-types/).

## License

MIT
