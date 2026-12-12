from __future__ import annotations

import json
import logging
import threading
from typing import Protocol

from contracts.json_serializable import JsonSerializable

logger = logging.getLogger(__name__)


def _thread_id(instance: JsonSerializable) -> object:
    for name in ("thread_id", "turn_id"):
        value: object = getattr(instance, name, None)
        if value is not None:
            return value
    return None


class _WebSocket(Protocol):
    """Structural type for a WebSocket connection that can send a string and close."""

    def send(self, data: str) -> None: ...

    def close(self) -> None: ...


class Websocket:
    """The Chalie frontend websocket channel: registry, lifecycle, broadcast."""

    _connections: set[_WebSocket] = set()
    _lock = threading.Lock()

    @classmethod
    def _connect(cls, ws: _WebSocket) -> None:
        with cls._lock:
            cls._connections.add(ws)

    @classmethod
    def _disconnect(cls, ws: _WebSocket) -> None:
        with cls._lock:
            cls._connections.discard(ws)

    @staticmethod
    def broadcast(instance: JsonSerializable | None, channel: str | None = None) -> None:
        if instance is None:
            return
        with Websocket._lock:
            targets = list(Websocket._connections)
        if not targets:
            return
        payload_dict = json.loads(instance.to_json())
        thread_id = _thread_id(instance)
        if getattr(instance, "thread_id", None) is None:
            payload_dict.pop("turn_id", None)
        if "input_id" in payload_dict:
            payload_dict["turn_id"] = payload_dict.pop("input_id")
        if thread_id is not None:
            payload_dict["thread_id"] = thread_id
            type_val = getattr(instance, "type", None)
            if type_val is not None:
                payload_dict.setdefault("type", type_val)
            row_ref = getattr(instance, "transcript_id", None)
            if row_ref is not None:
                payload_dict.setdefault("transcript_row_id", row_ref)
        if channel is not None:
            payload_dict.pop("type", None)
            payload_dict["channel"] = channel
        payload = json.dumps(payload_dict)
        dead: list[_WebSocket] = []
        for ws in targets:
            try:
                ws.send(payload)
            except Exception as exc:  # noqa: BLE001
                logger.warning("[WS] send failed, closing the connection so the client reconnects: %s", exc)
                dead.append(ws)
        if dead:
            with Websocket._lock:
                Websocket._connections.difference_update(dead)
            for ws in dead:
                try:
                    ws.close()
                except Exception as exc:  # noqa: BLE001
                    logger.debug("[WS] close after failed send: %s", exc)
