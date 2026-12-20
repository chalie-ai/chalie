from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient

_REGIONS: tuple[tuple[str, str], ...] = (
    ('International', 'https://dashscope-intl.aliyuncs.com/compatible-mode/v1'),
    ('China', 'https://dashscope.aliyuncs.com/compatible-mode/v1'),
    ('US (Virginia)', 'https://dashscope-us.aliyuncs.com/compatible-mode/v1'),
    ('Coding Plan', 'https://coding-intl.dashscope.aliyuncs.com/v1'),
    ('Coding Plan (China)', 'https://coding.dashscope.aliyuncs.com/v1'),
    ('Token Plan', 'https://token-plan.ap-southeast-1.maas.aliyuncs.com/compatible-mode/v1'),
    ('Token Plan (China)', 'https://token-plan.cn-beijing.maas.aliyuncs.com/compatible-mode/v1'),
)


class AlibabaClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'alibaba'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'alibaba'
    LABEL: ClassVar[str] = 'Alibaba Model Studio (Qwen)'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    ALIASES: ClassVar[tuple[str, ...]] = ('qwen', 'dashscope', 'china', 'international', 'coding plan', 'token plan')
    DEFAULT_BASE_URL: ClassVar[str] = _REGIONS[0][1]
    REGIONS: ClassVar[tuple[tuple[str, str], ...]] = _REGIONS

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()
