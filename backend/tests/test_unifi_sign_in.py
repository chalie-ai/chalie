from __future__ import annotations

import sqlite3
import threading
from collections.abc import Callable, Iterator
from concurrent.futures import Future
from typing import cast

import pytest
from flask import Flask
from flask.testing import FlaskClient

import capabilities
from abilities.ubiquiti import UbiquitiAbility
from configs.enums.policy_channel import PolicyChannel
from contracts.constants.auth import MASTER_USER_ID
from models.policy import Policy
from services.ask_user import AskUser, CodeReply
from services.vault_service import get_vault_service
from tests._browser_live import signed_in
from tests._delegates import (
    WAIT_S,
    RecordingClient,
    _forget_vault,
    listening,
    wait,
)
from tests.test_capability_https_setup import (
    DEVICE,
    DEVICES_PATH,
    LOGIN_PATH,
    Console,
    UnifiHandler,
    serve,
    set_up_unifi,
)

pytestmark = pytest.mark.unit

CODE = "048217"


_SIGN_IN = ("POST", LOGIN_PATH)
_DEVICES = ("GET", DEVICES_PATH)


@pytest.fixture
def app(db: sqlite3.Connection) -> Flask:
    from api import create_app  # noqa: PLC0415 — built per test, on the test's database

    built = create_app()
    built.config["TESTING"] = True
    return built


@pytest.fixture(autouse=True)
def no_ask_left_open() -> Iterator[None]:
    assert AskUser.open_asks() == [], "an earlier test left an ask open"
    yield
    left = AskUser.open_asks()
    for ask in left:
        AskUser.cancel(ask.ask_id)
    assert left == [], "the test left an ask open"


@pytest.fixture
def console() -> Iterator[Console]:
    with serve(UnifiHandler, None) as served:
        served.code = CODE
        yield served


@pytest.fixture
def client(
    app: Flask, console: Console, chat_provider: sqlite3.Connection
) -> Iterator[FlaskClient]:
    _forget_vault()
    vault = get_vault_service()
    vault.initialize(MASTER_USER_ID, "test-vault-password")
    vault.unlock(MASTER_USER_ID, "test-vault-password")
    Policy.upsert(MASTER_USER_ID, PolicyChannel.CHAT.value, UbiquitiAbility.NAME, "allow")
    saved_registry = dict(capabilities._capabilities_cache)
    capabilities._capabilities_cache.clear()
    brain, _token = signed_in(app)
    try:
        assert set_up_unifi(brain, console.url).status_code == 204
        yield brain
    finally:
        capabilities._capabilities_cache.clear()
        capabilities._capabilities_cache.update(saved_registry)
        _forget_vault()


class Frames:
    """Every frame broadcast to a screen, and an event for each ask opening and closing."""

    def __init__(self) -> None:
        self.asked = threading.Event()
        self.closed = threading.Event()

    def on_frame(self, frame: dict[str, object]) -> None:
        if frame["type"] == "ask_opened":
            self.asked.set()
        elif frame["type"] == "ask_closed":
            self.closed.set()


def of_type(ui: RecordingClient, kind: str) -> list[dict[str, object]]:
    return [frame for frame in ui.frames if frame["type"] == kind]


def first_ask(ui: RecordingClient, frames: Frames) -> str:
    wait(frames.asked, "the sign-in to ask for the 2FA code")
    return cast("str", of_type(ui, "ask_opened")[0]["ask_id"])


def device_lister() -> Callable[..., dict[str, object]]:
    handlers = {
        t["name"]: t["handler"]
        for t in capabilities.load_capabilities(MASTER_USER_ID)["ubiquiti"].get_tools()
    }
    return cast("Callable[..., dict[str, object]]", handlers["list_devices"])


def in_background(call: Callable[[], dict[str, object]]) -> Future[dict[str, object]]:
    done: Future[dict[str, object]] = Future()

    def run() -> None:
        try:
            done.set_result(call())
        except BaseException as exc:  # noqa: BLE001 — handed to the test through the future
            done.set_exception(exc)

    threading.Thread(target=run, name="unifi-call", daemon=True).start()
    return done


def macs(result: dict[str, object]) -> list[object]:
    return [
        cast("dict[str, object]", d)["mac"]
        for d in cast("list[object]", result["devices"])
    ]


def test_a_call_with_a_working_session_is_not_held_up_by_another_waiting_for_a_code(
    client: FlaskClient,
    console: Console,
) -> None:
    console.code = ""
    assert macs(device_lister()({}, None)) == [DEVICE["mac"]]
    console.code = CODE
    console.refuse_next = 1

    frames = Frames()
    with listening(frames.on_frame) as ui:
        waiting = in_background(lambda: device_lister()({}, None))
        ask_id = first_ask(ui, frames)
        other = in_background(lambda: device_lister()({}, None))
        assert macs(other.result(timeout=WAIT_S)) == [DEVICE["mac"]]
        assert not waiting.done() and [ask.ask_id for ask in AskUser.open_asks()] == [
            ask_id
        ]

        assert AskUser.reply(ask_id, CodeReply(code=CODE))
        assert macs(waiting.result(timeout=WAIT_S)) == [DEVICE["mac"]]

    assert console.requests()[2:] == [
        (*_DEVICES, 401),
        (*_SIGN_IN, 499),
        (*_DEVICES, 200),
        (*_SIGN_IN, 200),
        (*_DEVICES, 200),
    ]


def test_two_calls_with_no_session_share_one_sign_in_and_one_code(
    client: FlaskClient, console: Console
) -> None:
    second_waits = threading.Event()

    def second_stop_check() -> bool:
        second_waits.set()
        return False

    frames = Frames()
    with listening(frames.on_frame) as ui:
        first = in_background(lambda: device_lister()({}, None))
        ask_id = first_ask(ui, frames)
        second = in_background(
            lambda: device_lister()({}, None, should_stop=second_stop_check)
        )
        wait(second_waits, "the second call to wait for the first one's sign-in")

        assert AskUser.reply(ask_id, CodeReply(code=CODE))
        results = [first.result(timeout=WAIT_S), second.result(timeout=WAIT_S)]

    assert [macs(result) for result in results] == [[DEVICE["mac"]], [DEVICE["mac"]]]
    assert len(of_type(ui, "ask_opened")) == 1
    assert console.requests() == [
        (*_SIGN_IN, 499),
        (*_SIGN_IN, 200),
        (*_DEVICES, 200),
        (*_DEVICES, 200),
    ]
