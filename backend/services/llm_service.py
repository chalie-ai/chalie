import logging
import re
from typing import cast

logger = logging.getLogger(__name__)

_THINK_BLOCK_RE = re.compile(r"<think>((?:(?!</think>).)*)(?:</think>\s*)?", re.DOTALL | re.IGNORECASE)

_APP_URL = "https://chalie.ai"
_APP_TITLE = "Chalie"


def _app_user_agent() -> str:
    from services.app_version import get_version
    return f"Chalie/{get_version()}"


def _strip_think_blocks(text: str) -> tuple[str, str | None]:
    if not text or "<think>" not in text.lower():
        return text, None
    traces = [t for t in (m.group(1).strip() for m in _THINK_BLOCK_RE.finditer(text)) if t]
    stripped = _THINK_BLOCK_RE.sub("", text).strip()
    return stripped, "\n\n".join(traces) or None


def _is_thinking_rejection(exc: BaseException, body: dict[str, object]) -> bool:
    sent_thinking = any(key in body for key in ('reasoning_effort', 'thinking', 'reasoning'))
    return sent_thinking and getattr(exc, 'status_code', 0) == 400


def _resolve_api_key(config: dict[str, object]) -> str:
    api_key = config.get('api_key')
    if not api_key:
        raise ValueError(
            "API key not found in provider configuration. "
            "Store the API key in the database via the providers API "
            "(create: POST /api/providers/-1, update: POST /api/providers/<id>)"
        )
    return cast(str, api_key)
