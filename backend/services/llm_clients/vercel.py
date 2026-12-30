from __future__ import annotations

from typing import ClassVar

from services.llm_clients import media
from services.llm_clients.openai_compatible import OpenAICompatibleClient


class VercelClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'vercel'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'vercel'
    LABEL: ClassVar[str] = 'Vercel AI Gateway'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key · many vendors'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://ai-gateway.vercel.sh/v1'

    def _video_block(self, img: dict[str, object]) -> dict[str, object]:
        mime = str(img['mime_type'])
        return {
            "type": "file",
            "file": {"filename": "video", "file_data": f"data:{mime};base64,{media.encoded(img)}"},
        }
