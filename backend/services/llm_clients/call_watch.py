from __future__ import annotations

import logging
import threading
import time
from collections.abc import Callable
from types import TracebackType
from typing import TYPE_CHECKING, Self

from exceptions import ProviderTimeoutError

if TYPE_CHECKING:
    from contracts.provider_client import ProviderClient

CALL_DEADLINE_S = 30 * 60

_STOP_POLL_S = 1.0

logger = logging.getLogger(__name__)


class CallWatch:
    """Context manager ending an in-flight provider call through ``client.abort()`` —
    on ``stop()``, or once ``CALL_DEADLINE_S`` has passed since enter."""

    def __init__(self, client: ProviderClient, stop: Callable[[], bool] | None = None) -> None:
        self._client = client
        self._stop = stop
        self._done = threading.Event()
        self._deadline_hit = threading.Event()
        self._deadline_at = 0.0

    def __enter__(self) -> Self:
        self._deadline_at = time.monotonic() + CALL_DEADLINE_S
        threading.Thread(
            target=self._watch, name=f"call-watch-{id(self):x}", daemon=True,
        ).start()
        return self

    def __exit__(
        self,
        exc_type: type[BaseException] | None,
        exc_value: BaseException | None,
        traceback: TracebackType | None,
    ) -> None:
        self._done.set()
        if exc_value is not None and self._deadline_hit.is_set():
            raise ProviderTimeoutError(
                f"The AI provider did not answer within {CALL_DEADLINE_S // 60} minutes.",
            ) from exc_value

    def _watch(self) -> None:
        while not self._done.wait(_STOP_POLL_S):
            if self._stop is not None and self._stop():
                self._client.abort()
                return
            if time.monotonic() >= self._deadline_at:
                self._deadline_hit.set()
                logger.warning(
                    "[CallWatch] provider call passed its %s-minute deadline — aborting",
                    CALL_DEADLINE_S // 60,
                )
                self._client.abort()
                return
