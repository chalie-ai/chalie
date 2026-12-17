import json
from collections.abc import Iterator

import pytest

from models.ws_message import WsMessage
from services.websocket import Websocket

pytestmark = pytest.mark.unit


class _HalfOpenClient:
    def __init__(self) -> None:
        self.closed = False

    def send(self, data: str) -> None:
        raise BrokenPipeError("peer stopped reading")

    def close(self) -> None:
        self.closed = True


class _HealthyClient:
    def __init__(self) -> None:
        self.frames: list[dict[str, object]] = []

    def send(self, data: str) -> None:
        self.frames.append(json.loads(data))

    def close(self) -> None:
        pass


@pytest.fixture
def clients() -> Iterator[tuple[_HalfOpenClient, _HealthyClient]]:
    broken, healthy = _HalfOpenClient(), _HealthyClient()
    Websocket._connect(broken, 1)
    Websocket._connect(healthy, 1)
    yield broken, healthy
    Websocket._disconnect(broken)
    Websocket._disconnect(healthy)


# Bug reported on 2026-11-07: a socket whose send fails stays open, so its browser never reconnects and stops updating
def test_a_failed_send_closes_that_connection_and_keeps_serving_the_rest(
    clients: tuple[_HalfOpenClient, _HealthyClient],
) -> None:
    broken, healthy = clients

    Websocket.broadcast_all(WsMessage(type="ping"))

    assert broken.closed, "the unwritable connection was left open, so its browser never reconnects"
    assert broken not in Websocket._connections
    assert [f["type"] for f in healthy.frames] == ["ping"]

    Websocket.broadcast_all(WsMessage(type="ping"))

    assert [f["type"] for f in healthy.frames] == ["ping", "ping"]
