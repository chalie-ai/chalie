from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import (
    OpenAICompatibleClient,
    stable_conversation_key,
)


def _chat_completions_entry(entry: dict[str, object]) -> bool:
    return entry.get('recommended_api') in (None, 'chat-completions')


class _OpenCodeBase(OpenAICompatibleClient):

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ('limit.context',)

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, str | None]] | None, str | None]:
        from services.provider_probe import fetch_openai_compatible_models  # noqa: PLC0415
        return fetch_openai_compatible_models(
            host or cls.DEFAULT_BASE_URL, api_key, keep=_chat_completions_entry,
        )

    def _extra_create_kwargs(self, system: str) -> dict[str, object]:
        return {
            'extra_headers': {
                'x-opencode-session': stable_conversation_key(self.model, system),
            },
        }


class OpenCodeZenClient(_OpenCodeBase):
    PLATFORM: ClassVar[str] = 'opencode_zen'
    LABEL: ClassVar[str] = 'OpenCode Zen'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://opencode.ai/zen/v1'


class OpenCodeGoClient(_OpenCodeBase):
    PLATFORM: ClassVar[str] = 'opencode_go'
    LABEL: ClassVar[str] = 'OpenCode Go'
    DEFAULT_BASE_URL: ClassVar[str] = 'https://opencode.ai/zen/go/v1'
