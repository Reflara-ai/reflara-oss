"""Token cost estimation for the major LLM providers.

Prices are USD per single token, NOT per million tokens. Tables are kept
small and explicit; unknown models fall back to a conservative default
so cost data never silently degrades to zero.

Updated: 2026-05.
"""

from __future__ import annotations

# (input_per_token, output_per_token) in USD
_OPENAI: dict[str, tuple[float, float]] = {
    # GPT-4o family
    "gpt-4o": (2.50e-6, 10.00e-6),
    "gpt-4o-mini": (0.15e-6, 0.60e-6),
    "gpt-4o-2024-08-06": (2.50e-6, 10.00e-6),
    # GPT-4 turbo
    "gpt-4-turbo": (10.00e-6, 30.00e-6),
    "gpt-4-turbo-preview": (10.00e-6, 30.00e-6),
    # GPT-4
    "gpt-4": (30.00e-6, 60.00e-6),
    # 3.5
    "gpt-3.5-turbo": (0.50e-6, 1.50e-6),
    "gpt-3.5-turbo-0125": (0.50e-6, 1.50e-6),
    # o1
    "o1-preview": (15.00e-6, 60.00e-6),
    "o1-mini": (3.00e-6, 12.00e-6),
}

_ANTHROPIC: dict[str, tuple[float, float]] = {
    "claude-opus-4-7": (15.00e-6, 75.00e-6),
    "claude-opus-4-6": (15.00e-6, 75.00e-6),
    "claude-sonnet-4-6": (3.00e-6, 15.00e-6),
    "claude-3-5-sonnet-latest": (3.00e-6, 15.00e-6),
    "claude-3-5-sonnet-20241022": (3.00e-6, 15.00e-6),
    "claude-3-5-haiku-latest": (1.00e-6, 5.00e-6),
    "claude-3-haiku-20240307": (0.25e-6, 1.25e-6),
    "claude-3-opus-20240229": (15.00e-6, 75.00e-6),
    "claude-haiku-4-5-20251001": (1.00e-6, 5.00e-6),
    "claude-haiku-4-5": (1.00e-6, 5.00e-6),
}

_GEMINI: dict[str, tuple[float, float]] = {
    "gemini-1.5-pro": (1.25e-6, 5.00e-6),
    "gemini-1.5-flash": (0.075e-6, 0.30e-6),
    "gemini-2.0-flash-exp": (0.075e-6, 0.30e-6),
}

_GROQ: dict[str, tuple[float, float]] = {
    "llama-3.1-70b-versatile": (0.59e-6, 0.79e-6),
    "llama-3.1-8b-instant": (0.05e-6, 0.08e-6),
    "mixtral-8x7b-32768": (0.24e-6, 0.24e-6),
}

# Tables registered by provider name (matches frontend ProviderType).
_TABLES: dict[str, dict[str, tuple[float, float]]] = {
    "openai": _OPENAI,
    "anthropic": _ANTHROPIC,
    "gemini": _GEMINI,
    "groq": _GROQ,
    "ollama": {},  # self-hosted — zero cost
    "openrouter": {},  # billed elsewhere; opaque to us
}

# Conservative default when model is unknown — never silently zero.
_DEFAULT = (1.0e-6, 3.0e-6)


def estimate(
    provider: str, model: str, prompt_tokens: int, completion_tokens: int
) -> float:
    """Return estimated cost in USD.

    Unknown providers/models fall back to a small default so debugging
    information about expense is preserved rather than zeroed out. The
    actual billed amount on the user's provider account is authoritative.
    """
    table = _TABLES.get(provider.lower(), {})
    rates = table.get(model) or _match_prefix(table, model) or _DEFAULT
    return (prompt_tokens * rates[0]) + (completion_tokens * rates[1])


def _match_prefix(
    table: dict[str, tuple[float, float]], model: str
) -> tuple[float, float] | None:
    """Find the longest registered model name that is a prefix of `model`.

    Catches versioned variants like ``gpt-4o-2024-08-06`` matching
    ``gpt-4o``. Falls back to None — caller decides default.
    """
    best: str | None = None
    for key in table:
        if model.startswith(key) and (best is None or len(key) > len(best)):
            best = key
    return table[best] if best else None
