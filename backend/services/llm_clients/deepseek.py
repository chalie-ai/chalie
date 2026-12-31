from __future__ import annotations

import logging
from typing import TYPE_CHECKING, ClassVar

from configs.enums.thinking_level import ThinkingLevel
from services.llm_clients.openai_compatible import (
    OpenAICompatibleClient,
    _as_dict,
    _positive_int,
    _select_models_entry,
)
from services.llm_clients.thinking_map import DEEPSEEK_REASONING_EFFORTS

if TYPE_CHECKING:
    import openai as _openai_mod

logger = logging.getLogger(__name__)


class DeepSeekClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'deepseek'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'deepseek'
    LABEL: ClassVar[str] = 'DeepSeek'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://api.deepseek.com'

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()

    REASONING_EFFORTS: ClassVar[dict[ThinkingLevel, str]] = DEEPSEEK_REASONING_EFFORTS

    _REPORTED_MAX_OUTPUT: ClassVar[dict[tuple[object, str], int]] = {}

    def _max_output(self, client: "_openai_mod.OpenAI") -> int | None:
        key = (self._config.get('host'), self.model)
        cached = self._REPORTED_MAX_OUTPUT.get(key)
        if cached is not None:
            return cached
        try:
            entries = list(client.models.list())
        except Exception as exc:
            logger.warning("[DeepSeekClient] could not read the output limit of %s: %s", self.model, exc)
            return None
        reported = _positive_int(_as_dict(_select_models_entry(entries, self.model)).get('max_output_tokens'))
        if reported is not None:
            self._REPORTED_MAX_OUTPUT[key] = reported
        return reported
