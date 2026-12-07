from __future__ import annotations

import logging
import re
import threading
from dataclasses import asdict
from typing import TYPE_CHECKING, cast

from configs.enums.provider_type import ProviderType
from exceptions import ContextLimit, ProviderError
from models.provider_response import ProviderResponse
from models.turn_signal import TurnSignal
from services.llm_clients.call_watch import CallWatch
from services.llm_clients.factory import build_client
from services.llm_log_service import LlmLogService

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

logger = logging.getLogger(__name__)


def _window_of(config: dict[str, object], client: ProviderClient | None = None) -> int:
    from services.provider_db_service import ProviderDbService  # noqa: PLC0415

    return ProviderDbService().pin_context_window(config, client)


class ProviderService:
    """Sends provider requests, resolves selection/limits, sanitises tool args."""

    def __init__(self, mp: MessageProcessor) -> None:
        self.mp = mp
        self.aborted = threading.Event()

    def send(self, request: ProviderRequest) -> ProviderResponse:
        config = self._select(request.type)
        client = build_client(config)
        window = _window_of(config, client)
        request.context_window = window
        try:
            api_reply = ProviderService.call(client, cast("ProviderApiRequest", request), stop=self._stop_requested)
        except ContextLimit as limit:
            limit.mp = self.mp
            limit.window = limit.window or window
            raise
        return ProviderResponse(**asdict(api_reply))

    @staticmethod
    def call(
        client: ProviderClient, dto: ProviderApiRequest, stop: Callable[[], bool] | None = None,
    ) -> ProviderApiResponse:
        with CallWatch(client, stop=stop):
            reply = client.send(dto)
        LlmLogService.record(reply)
        return reply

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

    def emit_retry(self, attempt: int, max_attempts: int, message: str) -> None:
        signal = TurnSignal.provider_retry(
            self.mp.turn_id, self.mp.config.type_value(), attempt, max_attempts, message,
        )
        self.mp.push_websocket(signal)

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
