from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient

_REGIONS: tuple[tuple[str, str], ...] = (
    ('Global', 'https://tokenhub-intl.tencentcloudmaas.com/v1'),
    ('China', 'https://tokenhub.tencentcloudmaas.com/v1'),
    ('US', 'https://tokenhub-us.tencentcloudmaas.com/v1'),
)


class TencentTokenHubClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'tencent_tokenhub'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'tencent-tokenhub'
    LABEL: ClassVar[str] = 'Tencent TokenHub'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    ALIASES: ClassVar[tuple[str, ...]] = ('hunyuan', 'china')
    DEFAULT_BASE_URL: ClassVar[str] = _REGIONS[0][1]
    REGIONS: ClassVar[tuple[tuple[str, str], ...]] = _REGIONS

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ('context_size', 'max_input_tokens')
