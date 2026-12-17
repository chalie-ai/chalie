from __future__ import annotations

import logging
import re
import threading
from dataclasses import asdict
from typing import TYPE_CHECKING, TypeVar, cast

from configs.enums.provider_type import ProviderType
from exceptions import ContextLimit, ProviderError, ProviderTimeoutError
from models.provider_response import ProviderResponse
from services.llm_clients.call_watch import CallWatch
from services.llm_clients.factory import build_client
from services.llm_log_service import LlmLogService
from services.llm_transport import StreamSinkLike, StreamTransport, StreamUnsupported

if TYPE_CHECKING:
    from collections.abc import Callable

    from controllers.message_processor import MessageProcessor
    from models.provider_request import ProviderRequest
    from contracts.provider_client import ProviderClient
    from services.provider_api import ProviderApiRequest, ProviderApiResponse

_LLM_SENTINEL_PATTERNS = (
    re.compile(r'<\|[^|<>]*\|>'),
    re.compile(r'<\|[^|<>]*\|'),
)

_ATTEMPT_DEADLINES_S: tuple[int, ...] = (10 * 60, 15 * 60, 30 * 60, 30 * 60, 30 * 60)

_NO_STREAM: set[tuple[object | None, str]] = set()
_NO_STREAM_LOCK = threading.Lock()

T = TypeVar("T")

logger = logging.getLogger(__name__)


def _window_of(config: dict[str, object]) -> int:
    from services.provider_db_service import ProviderDbService  # noqa: PLC0415

    return ProviderDbService().pin_context_window(config)


class ProviderService:
    """Sends provider requests, resolves selection/limits, sanitises tool args."""

    def __init__(self, mp: MessageProcessor) -> None:
        self.mp = mp
        self.aborted = threading.Event()

    def send(
        self, request: ProviderRequest, sink: StreamSinkLike | None = None,
    ) -> ProviderResponse:
        config = self._select(request.type)
        window = _window_of(config)
        request.context_window = window
        try:
            api_reply = ProviderService.call(
                config, cast("ProviderApiRequest", request), stop=self._stop_requested, sink=sink,
            )
        except ContextLimit as limit:
            limit.mp = self.mp
            limit.window = limit.window or window
            raise
        return ProviderResponse(**asdict(api_reply))

    @staticmethod
    def call(
        config: dict[str, object], dto: ProviderApiRequest, stop: Callable[[], bool] | None = None,
        sink: StreamSinkLike | None = None,
    ) -> ProviderApiResponse:
        def work(client: ProviderClient) -> ProviderApiResponse:
            wire = client.wire(dto)
            if sink is not None and client.STREAMS:
                key = (config.get("id"), client.model)
                with _NO_STREAM_LOCK:
                    no_stream = key in _NO_STREAM
                if not no_stream:
                    try:
                        return StreamTransport(sink).execute(client, wire)
                    except StreamUnsupported as refused:
                        with _NO_STREAM_LOCK:
                            _NO_STREAM.add(key)
                        logger.info(
                            "[ProviderService] provider %s model %s does not stream — plain transport from now on",
                            config.get("id"), client.model,
                        )
                        if refused.reply is not None:
                            return refused.reply
            return client.TRANSPORT().execute(client, wire)

        reply = ProviderService.run(config, work, stop)
        LlmLogService.record(reply)
        return reply

    @staticmethod
    def run(
        config: dict[str, object], work: Callable[[ProviderClient], T], stop: Callable[[], bool] | None = None,
    ) -> T:
        def attempt(deadline_s: int) -> T:
            client = build_client(config)
            with CallWatch(client, deadline_s, stop=stop):
                return work(client)

        total = len(_ATTEMPT_DEADLINES_S)
        for number, deadline_s in enumerate(_ATTEMPT_DEADLINES_S[:-1], start=1):
            try:
                return attempt(deadline_s)
            except ProviderTimeoutError as exc:
                logger.warning("[ProviderService] attempt %s/%s timed out — resending: %s", number, total, exc)
        return attempt(_ATTEMPT_DEADLINES_S[-1])

    def _stop_requested(self) -> bool:
        if not self.mp.turn_execution_service.should_stop():
            return False
        logger.info("[ProviderService] turn %s stopped — aborting its provider call", self.mp.turn_id)
        self.aborted.set()
        return True

    def context_limit(self, provider_type: ProviderType = ProviderType.CHAT) -> int:
        return _window_of(self._select(provider_type))

    def selected_provider(self) -> ProviderClient:
        return self._resolve(ProviderType.CHAT)

    def image_limit(self) -> int:
        from services.provider_db_service import ProviderDbService, effective_image_limit  # noqa: PLC0415

        provider_id = self._select(self.mp.provider_type()).get("id")
        if not isinstance(provider_id, int):
            return 0
        row = ProviderDbService().get_provider_by_id(provider_id)
        return effective_image_limit(row) if row else 0

    def resolve_thinking_mode(self) -> str | None:
        return cast(
            "str | None",
            self.mp.config.thinking_mode or self.mp.thinking_override or self.mp.thinking_level,
        )

    def sanitize_args(self, value: object) -> object:
        if isinstance(value, str):
            for pattern in _LLM_SENTINEL_PATTERNS:
                value = pattern.sub("", value)
            return value.strip()
        if isinstance(value, list):
            return [self.sanitize_args(v) for v in value]
        if isinstance(value, dict):
            return {k: self.sanitize_args(v) for k, v in value.items()}
        return value

    def _select(self, provider_type: ProviderType) -> dict[str, object]:
        from services.provider_db_service import ProviderDbService  # noqa: PLC0415

        if provider_type is ProviderType.VISION:
            vision = ProviderDbService().get_vision_provider()
            if not vision:
                raise RuntimeError("VISION type requested but no vision provider configured")
            return dict(vision)
        if provider_type is ProviderType.DELEGATE:
            delegate = ProviderDbService().get_delegate_provider()
            if not delegate:
                raise RuntimeError("DELEGATE type requested but no delegate or selected provider configured")
            return dict(delegate)
        if provider_type is not ProviderType.CHAT:
            raise ProviderError(f"Unsupported provider type for send: {provider_type}")

        from services.provider_cache_service import ProviderCacheService  # noqa: PLC0415
        return dict(ProviderCacheService.chat_provider(self.mp.provider_id))

    def _resolve(self, provider_type: ProviderType) -> ProviderClient:
        return build_client(self._select(provider_type))
