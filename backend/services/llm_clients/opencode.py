from __future__ import annotations

from typing import ClassVar

from services.llm_clients.openai_compatible import (
    OpenAICompatibleClient,
    stable_conversation_key,
)

_REGIONS: tuple[tuple[str, str], ...] = (
    ('Zen', 'https://opencode.ai/zen/v1'),
    ('Go', 'https://opencode.ai/zen/go/v1'),
)


def _chat_completions_entry(entry: dict[str, object]) -> bool:
    return entry.get('recommended_api') in (None, 'chat-completions')


class OpenCodeClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'opencode'
    LABEL: ClassVar[str] = 'OpenCode'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    ALIASES: ClassVar[tuple[str, ...]] = ('zen', 'go')
    DEFAULT_BASE_URL: ClassVar[str] = _REGIONS[0][1]
    REGIONS: ClassVar[tuple[tuple[str, str], ...]] = _REGIONS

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
