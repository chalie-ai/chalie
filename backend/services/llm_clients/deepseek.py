from __future__ import annotations

from typing import TYPE_CHECKING, ClassVar

from configs.enums.thinking_level import ThinkingLevel
from services.llm_clients.max_output import reported_max_output
from services.llm_clients.openai_compatible import (
    OpenAICompatibleClient,
    _as_dict,
    _positive_int,
    _select_models_entry,
)
from services.llm_clients.thinking_map import DEEPSEEK_REASONING_EFFORTS

if TYPE_CHECKING:
    import openai as _openai_mod


class DeepSeekClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'deepseek'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'deepseek'
    LABEL: ClassVar[str] = 'DeepSeek'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.deepseek.com'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()

    REASONING_EFFORTS: ClassVar[dict[ThinkingLevel, str]] = DEEPSEEK_REASONING_EFFORTS

    def _max_output(self, client: "_openai_mod.OpenAI") -> int | None:
        def listed() -> int | None:
            entry = _select_models_entry(list(client.models.list()), self.model)
            return _positive_int(_as_dict(entry).get('max_output_tokens'))

        return reported_max_output(str(client.base_url), self.model, listed)
