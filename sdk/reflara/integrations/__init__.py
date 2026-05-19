"""Third-party integration adapters.

Each submodule is independent and importable only if the underlying
library is installed. Calling ``reflara.init(auto_patch=True)``
attempts to register every integration whose library is present and
silently skips the rest.

For users who want explicit control:

    from reflara.integrations.langchain import ReflaraCallbackHandler
    from reflara.integrations.litellm import register as register_litellm
    from reflara.integrations.langgraph import instrument as instrument_langgraph
    from reflara.integrations.pydantic_ai import wrap as wrap_pydantic_agent
"""

from __future__ import annotations

import logging
from typing import Callable

logger = logging.getLogger("reflara")

# Registration entries — populated lazily so we don't ImportError at
# module import time when an integration's library isn't installed.
_REGISTERED: set[str] = set()


def auto_register_all() -> list[str]:
    """Best-effort: register every integration whose library is present.

    Returns the names of integrations that were registered this call.
    Safe to call repeatedly — already-registered integrations are
    skipped.
    """
    newly: list[str] = []
    for name, registrar in _candidates():
        if name in _REGISTERED:
            continue
        try:
            registrar()
        except Exception as exc:
            logger.debug("reflara: skipping %s: %s", name, exc)
            continue
        _REGISTERED.add(name)
        newly.append(name)
        logger.debug("reflara: registered %s integration", name)
    return newly


def _candidates() -> list[tuple[str, Callable[[], None]]]:
    """Lazy import of each integration module."""

    def _langchain() -> None:
        from .langchain import register as r

        r()

    def _litellm() -> None:
        from .litellm import register as r

        r()

    def _langgraph() -> None:
        from .langgraph import register as r

        r()

    def _pydantic_ai() -> None:
        from .pydantic_ai import register as r

        r()

    return [
        ("langchain", _langchain),
        ("litellm", _litellm),
        ("langgraph", _langgraph),
        ("pydantic_ai", _pydantic_ai),
    ]
