from __future__ import annotations

from typing import ClassVar
from urllib.parse import urlsplit

from configs.enums.thinking_level import ThinkingLevel
from services.llm_clients.anthropic import AnthropicClient
from services.llm_clients.context_window import DEFAULT_WINDOW
from services.llm_clients.model_efforts import effort_for
from services.llm_clients.thinking_map import ANTHROPIC_EFFORTS

_REGIONS: tuple[tuple[str, str], ...] = (
    ('Global', 'https://api.minimax.io/anthropic'),
    ('China', 'https://api.minimax.cn/anthropic'),
)


class MiniMaxClient(AnthropicClient):
    """MiniMax over its Anthropic-compatible endpoint."""

    PLATFORM: ClassVar[str] = 'minimax'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'minimax'
    LABEL: ClassVar[str] = 'MiniMax'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    ALIASES: ClassVar[tuple[str, ...]] = ('china', 'global')
    DEFAULT_BASE_URL: ClassVar[str] = _REGIONS[0][1]
    REGIONS: ClassVar[tuple[tuple[str, str], ...]] = _REGIONS
    REQUIRES_KEY: ClassVar[bool] = True
    REQUIRES_HOST: ClassVar[bool] = True

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, object]] | None, str | None]:
        from services.provider_probe import fetch_openai_compatible_models  # noqa: PLC0415
        origin = urlsplit(host or cls.DEFAULT_BASE_URL)
        return fetch_openai_compatible_models(f"{origin.scheme}://{origin.netloc}/v1", api_key)

    def _thinking_native(self, level: ThinkingLevel, max_tokens: int) -> dict[str, object]:
        if level == ThinkingLevel.NONE:
            return {'thinking': {'type': 'disabled'}}
        return {
            'thinking': {'type': 'adaptive'},
            'output_config': {
                'effort': effort_for(self.MODELS_DEV_PROVIDER, self.model, level) or ANTHROPIC_EFFORTS[level],
            },
        }

    def get_context_limit(self) -> int | None:
        return DEFAULT_WINDOW

    def _video_block(self, img: dict[str, object]) -> dict[str, object]:
        mime = str(img['mime_type'])
        if mime == 'video/quicktime':
            mime = 'video/mov'
        return {
            "type": "video",
            "source": {"type": "base64", "media_type": mime, "data": img['data']},
        }
