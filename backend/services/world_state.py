import logging
import threading
from dataclasses import dataclass, field
from datetime import datetime
from typing import cast

from services.durable_timestamp import DurableTimestamp
from services.time_utils import utc_now, parse_utc

logger = logging.getLogger(__name__)

_STORE_KEY_LAST_USER_MESSAGE = "world_state:last_user_message_at"

_DG_KEY_LAST_USER_MESSAGE = "world_state_last_user_message_at"
_SOURCE_LAST_USER_MESSAGE = "world_state"


@dataclass(frozen=True)
class Signal:
    source: str
    kind: str
    payload: dict[str, object] = field(default_factory=dict)
    received_at: datetime = field(default_factory=utc_now)


class WorldState:
    """In-process singleton; sole owner of world-state data, lock-protected."""

    def __init__(self, user_id: int) -> None:
        self._store: dict[str, object] = {}
        self._lock = threading.Lock()
        self._user_msg_clock = DurableTimestamp(
            memory_key=_STORE_KEY_LAST_USER_MESSAGE,
            data_graph_key=_DG_KEY_LAST_USER_MESSAGE,
            source=_SOURCE_LAST_USER_MESSAGE,
            user_id=user_id,
        )
        self._hydrate_last_user_message_at()

    def set(self, type: str, value: dict[str, object]) -> "WorldState":
        with self._lock:
            self._store[type] = value
        return self

    def get(self, type: str) -> dict[str, object]:
        with self._lock:
            return dict(cast("dict[str, object]", self._store.get(type)) or {})

    def absorb(self, signal: Signal) -> None:
        persist_user_message: datetime | None = None
        with self._lock:
            if signal.kind == "user_message":
                self._store[_STORE_KEY_LAST_USER_MESSAGE] = signal.received_at.isoformat()
                persist_user_message = signal.received_at

        if persist_user_message is not None:
            self._user_msg_clock.persist(persist_user_message)

    def _hydrate_last_user_message_at(self) -> None:
        try:
            hydrated = self._user_msg_clock.load()
        except Exception as exc:
            logger.warning("[WorldState] hydrate last_user_message_at failed: %s", exc)
            return
        if hydrated is not None:
            with self._lock:
                self._store[_STORE_KEY_LAST_USER_MESSAGE] = hydrated.isoformat()

    def snapshot(self) -> dict[str, object]:
        with self._lock:
            raw_msg = self._store.get(_STORE_KEY_LAST_USER_MESSAGE)
            return {
                "last_user_message_at": parse_utc(cast("str", raw_msg)) if raw_msg is not None else None,
            }