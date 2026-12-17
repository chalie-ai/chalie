from __future__ import annotations

from typing import TYPE_CHECKING, ClassVar, Protocol

from services.llm_clients.socket_abort import SocketAbort
from services.provider_api import ProviderApiRequest, ProviderApiResponse

if TYPE_CHECKING:
    from services.llm_transport import ProviderHttpError, StreamDelta, WireRequest


class ProviderClient(Protocol):
    """Thin client, one per provider platform: turns a ProviderApiRequest into its wire call and the reply back."""

    CONTENT_FIELD_LABEL: ClassVar[str]

    PLATFORM: ClassVar[str]

    LABEL: ClassVar[str]

    DEFAULT_BASE_URL: ClassVar[str]

    REQUIRES_KEY: ClassVar[bool]
    REQUIRES_HOST: ClassVar[bool]

    STREAMS: ClassVar[bool]

    RATE_LIMIT_PROVIDER: ClassVar[str]

    TRANSPORT: ClassVar[type[Transport]]

    socket_abort: SocketAbort

    model: str

    def __init__(self, config: dict[str, object]) -> None:
        ...

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, str | None]] | None, str | None]:
        ...

    def wire(self, dto: ProviderApiRequest) -> WireRequest:
        ...

    def streamed(self, wire: WireRequest) -> WireRequest:
        ...

    def fold(self, acc: dict[str, object], event: dict[str, object]) -> StreamDelta:
        ...

    def parse(self, payload: dict[str, object], latency_ms: int) -> ProviderApiResponse:
        ...

    def degrade(self, wire: WireRequest, err: ProviderHttpError) -> WireRequest | None:
        ...

    def abort(self) -> None:
        ...

    def get_context_limit(self) -> int | None:
        ...


class Transport(Protocol):
    def execute(self, client: ProviderClient, wire: WireRequest) -> ProviderApiResponse:
        ...
