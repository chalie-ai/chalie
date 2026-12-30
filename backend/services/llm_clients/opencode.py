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
    ) -> tuple[list[dict[str, object]] | None, str | None]:
        from services.provider_probe import fetch_openai_compatible_models  # noqa: PLC0415
        return fetch_openai_compatible_models(
            host or cls.DEFAULT_BASE_URL, api_key, keep=_chat_completions_entry,
            window_fields=cls.WINDOW_FIELDS,
        )

    def _extra_create_kwargs(self, system: str) -> dict[str, object]:
        return {
            'extra_headers': {
                'x-opencode-session': stable_conversation_key(self.model, system),
            },
        }


class OpenCodeZenClient(_OpenCodeBase):
    PLATFORM: ClassVar[str] = 'opencode_zen'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'opencode'
    LABEL: ClassVar[str] = 'OpenCode Zen'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key · curated models, pay as you go'
    ALIASES: ClassVar[tuple[str, ...]] = ('opencode', 'zen')
    DEFAULT_BASE_URL: ClassVar[str] = 'https://opencode.ai/zen/v1'


class OpenCodeGoClient(_OpenCodeBase):
    PLATFORM: ClassVar[str] = 'opencode_go'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'opencode-go'
    LABEL: ClassVar[str] = 'OpenCode Go'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key · open models subscription'
    ALIASES: ClassVar[tuple[str, ...]] = ('opencode', 'go')
    DEFAULT_BASE_URL: ClassVar[str] = 'https://opencode.ai/zen/go/v1'
