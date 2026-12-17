from __future__ import annotations

from typing import ClassVar

from models.model import Model


class LlmCallLog(Model):
    """One counted LLM call: tokens in, out and served from cache."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id",
        "user_id",
        "provider",
        "model",
        "tokens_input",
        "tokens_output",
        "tokens_cache",
        "created_at",
    )

    user_id: int | None

    @classmethod
    def get_table(cls) -> str:
        return "llm_call_log"
