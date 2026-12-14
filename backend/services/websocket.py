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

    _connections: dict[_WebSocket, threading.Lock] = {}
    _lock = threading.Lock()

    @classmethod
    def _connect(cls, ws: _WebSocket) -> None:
        with cls._lock:
            cls._connections[ws] = threading.Lock()

    @classmethod
    def _disconnect(cls, ws: _WebSocket) -> None:
        with cls._lock:
            cls._connections.pop(ws, None)

    @staticmethod
    def _payload(instance: JsonSerializable, channel: str | None) -> str:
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
        return json.dumps(payload_dict)

    @staticmethod
    def _deliver(targets: list[tuple[_WebSocket, threading.Lock]], payload: str) -> None:
        dead: list[_WebSocket] = []
        for ws, send_lock in targets:
            try:
                with send_lock:
                    ws.send(payload)
            except Exception as exc:  # noqa: BLE001
                logger.warning("[WS] send failed, closing the connection so the client reconnects: %s", exc)
                dead.append(ws)
        if dead:
            with Websocket._lock:
                for ws in dead:
                    Websocket._connections.pop(ws, None)
            for ws in dead:
                try:
                    ws.close()
                except Exception as exc:  # noqa: BLE001
                    logger.debug("[WS] close after failed send: %s", exc)

    @staticmethod
    def send_to(ws: _WebSocket, instance: JsonSerializable) -> None:
        with Websocket._lock:
            send_lock = Websocket._connections.get(ws)
        if send_lock is None:
            return
        Websocket._deliver([(ws, send_lock)], Websocket._payload(instance, None))

    @staticmethod
    def broadcast(instance: JsonSerializable | None, channel: str | None = None) -> None:
        if instance is None:
            return
        with Websocket._lock:
            targets = list(Websocket._connections.items())
        if not targets:
            return
        Websocket._deliver(targets, Websocket._payload(instance, channel))
