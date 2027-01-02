from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import OpenAICompatibleClient, VideoUpload

_REGIONS: tuple[tuple[str, str], ...] = (
    ('API', 'https://api.stepfun.ai/v1'),
    ('Step Plan', 'https://api.stepfun.ai/step_plan/v1'),
)


class StepFunClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'stepfun'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'stepfun-ai'
    LABEL: ClassVar[str] = 'StepFun'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    ALIASES: ClassVar[tuple[str, ...]] = ('step plan',)
    DEFAULT_BASE_URL: ClassVar[str] = _REGIONS[0][1]
    REGIONS: ClassVar[tuple[tuple[str, str], ...]] = _REGIONS

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ()

    VIDEO_UPLOAD: ClassVar[VideoUpload | None] = VideoUpload('storage', 'stepfile', inline_path='/step_plan')
