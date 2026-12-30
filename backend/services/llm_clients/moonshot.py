from __future__ import annotations

from typing import ClassVar
from urllib.parse import urlparse

from configs.enums.thinking_level import ThinkingLevel
from services.llm_clients.openai_compatible import OpenAICompatibleClient, VideoUpload
from services.llm_clients.thinking_map import MOONSHOT_REASONING_EFFORTS

_REGIONS: tuple[tuple[str, str], ...] = (
    ('Global', 'https://api.moonshot.ai/v1'),
    ('China', 'https://api.moonshot.cn/v1'),
    ('Kimi Code', 'https://api.kimi.ai/coding/v1'),
    ('Kimi Code (China)', 'https://api.kimi.com/coding/v1'),
)


class MoonshotClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'moonshot'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'moonshotai'
    LABEL: ClassVar[str] = 'Moonshot AI (Kimi)'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    ALIASES: ClassVar[tuple[str, ...]] = ('kimi', 'kimi code', 'china', 'global')
    DEFAULT_BASE_URL: ClassVar[str] = _REGIONS[0][1]
    REGIONS: ClassVar[tuple[tuple[str, str], ...]] = _REGIONS

    REASONING_EFFORTS: ClassVar[dict[ThinkingLevel, str]] = MOONSHOT_REASONING_EFFORTS

    def _video_upload(self) -> VideoUpload | None:
        host = str(self._config.get('host') or self.DEFAULT_BASE_URL)
        if urlparse(host).path.startswith('/coding'):
            return None
        return VideoUpload('video', 'ms')
