from __future__ import annotations

from typing import ClassVar, Protocol

from services.provider_api import ProviderApiRequest, ProviderApiResponse

PROVIDER_GROUPS: tuple[str, ...] = ('frontier', 'hosted', 'local', 'other')


class ProviderClient(Protocol):
    """Thin client, one per provider platform: turns a ProviderApiRequest into its wire call and the reply back."""

    CONTENT_FIELD_LABEL: ClassVar[str]

    PLATFORM: ClassVar[str]

    LABEL: ClassVar[str]

    GROUP: ClassVar[str]

    DESCRIPTION: ClassVar[str]

    ALIASES: ClassVar[tuple[str, ...]] = ()

    DEFAULT_BASE_URL: ClassVar[str]

    REGIONS: ClassVar[tuple[tuple[str, str], ...]]

    REQUIRES_KEY: ClassVar[bool]
    REQUIRES_HOST: ClassVar[bool]

    MODELS_DEV_PROVIDER: ClassVar[str | None] = None

    def __init__(self, config: dict[str, object]) -> None:
        ...

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, object]] | None, str | None]:
        ...

    def send(self, dto: ProviderApiRequest) -> ProviderApiResponse:
        ...

    def abort(self) -> None:
        ...

    def get_context_limit(self) -> int | None:
        ...

    def delete_upload(self, file_id: str) -> None:
        ...
