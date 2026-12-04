"""Feature test: which model a turn compaction and a thread compaction run on.

When a reply in a thread runs out of room, the fold of its own steps and the
thread fold it escalates to run on the model of the turn they shrink, and
neither starts a thread of its own.

Real throughout: the ``MessageProcessor`` step loop, the thread settings
endpoint and the migrated SQLite database. The only substitution is the LLM
network boundary (``services.provider_service.build_client``): it builds one
client per provider row, as the real factory does, and records the row and the
thinking level of every call before the scripted double answers it.
"""

from __future__ import annotations

import threading
from collections.abc import Callable, Generator
from contextlib import contextmanager
from typing import Protocol, cast
from unittest.mock import patch

import pytest
from flask.testing import FlaskClient

from abilities.find_tools import FindToolsAbility
from configs.channels.user import UserConfig
from configs.enums.channels import Channel
from configs.enums.thinking_level import ThinkingLevel
from controllers.message_processor import MessageProcessor
from exceptions.exception import ContextLimit
from models.provider_response import ProviderResponse
from models.thread import Thread
from services.provider_api import ProviderApiRequest
from tests._delegates import BUILD_CLIENT, ChannelProvider, calls, drain, text, tool
from tests.test_thread_settings import _change
from tests.test_turn_compaction import _COMPACTION_MARK, _TURN_COMPACTION_MARK
from tests.test_turn_join import AuthedClient

pytestmark = pytest.mark.unit


Call = tuple[int, ThinkingLevel]


class _Answers(Protocol):
    def get_context_limit(self) -> int: ...
    def send(self, dto: ProviderApiRequest) -> ProviderResponse: ...


class _Lanes:
    """Builds a client per provider row and records, under the route
    *route_of* names, the row and thinking level each call went out on.
    *answers* answers every call."""

    def __init__(self, answers: _Answers, route_of: Callable[[ProviderApiRequest], str]) -> None:
        self._answers = answers
        self._route_of = route_of
        self._lock = threading.Lock()
        self._calls: list[tuple[str, int, ThinkingLevel]] = []

    def build(self, config: dict[str, object], *_a: object, **_k: object) -> _Client:
        return _Client(self, cast("int", config["id"]))

    def send(self, dto: ProviderApiRequest, provider_id: int) -> ProviderResponse:
        with self._lock:
            self._calls.append((self._route_of(dto), provider_id, dto.thinking_mode))
        return self._answers.send(dto)

    def get_context_limit(self) -> int:
        return self._answers.get_context_limit()

    def on(self, route: str) -> list[Call]:
        """Every call on *route*, in arrival order; fails on none, so a check
        over them can never pass vacuously."""
        with self._lock:
            found = [(provider_id, level) for r, provider_id, level in self._calls if r == route]
        assert found, f"no call on the {route} route"
        return found


class _Client:
    def __init__(self, lanes: _Lanes, provider_id: int) -> None:
        self._lanes = lanes
        self._provider_id = provider_id

    def get_context_limit(self) -> int:
        return self._lanes.get_context_limit()

    def abort(self) -> None:
        """Nothing in flight to abort: every call answers at once or on its gate."""

    def send(self, dto: ProviderApiRequest) -> ProviderResponse:
        return self._lanes.send(dto, self._provider_id)


@contextmanager
def _serving(lanes: _Lanes, release: Callable[[], None] = lambda: None) -> Generator[None, None, None]:
    """Serve every provider call through *lanes* for the block; on the way out
    open every held call and wait for every turn to end."""
    with patch(BUILD_CLIENT, side_effect=lanes.build):
        try:
            yield
        finally:
            release()
            drain()


def _channel_lanes(provider: ChannelProvider) -> _Lanes:
    return _Lanes(cast("_Answers", provider), cast("Callable[[ProviderApiRequest], str]", provider.route))


def _chat(raw_input: str, turn_id: int = -1) -> MessageProcessor:
    """Start a chat turn — a new thread, or a reply into *turn_id*."""
    mp = MessageProcessor(UserConfig(), turn_id=turn_id, raw_input=raw_input)
    mp.begin()
    return mp


def _first_thread(client: FlaskClient, provider_id: int, level: str) -> int:
    """Run the chat's first thread, then set it to *provider_id* at *level*
    through the settings endpoint, so the next new thread copies them; return
    its turn id."""
    provider = ChannelProvider(chat=[text("Noted.")])
    with _serving(_channel_lanes(provider), provider.release_all):
        mp = _chat("remember that the plan is due on Friday")
        mp.result()
    turn_id = mp.turn_id
    _change(client, turn_id, provider_id, level)
    return turn_id


class _OverrunProvider:
    """Scripts the turn that runs out of room: it makes one real tool call, is
    refused for length twice — once with a step to fold, once with only the fold
    left — and then answers. Both compaction passes are answered on whatever
    model they are sent to, and nothing is measured: the refusals come from
    ``send``, as the only shape a real refusal has."""

    def __init__(self) -> None:
        self._made_its_call = False
        self._refusals = 2

    def get_context_limit(self) -> int:
        return 131_072

    def send(self, dto: ProviderApiRequest) -> ProviderResponse:
        if _TURN_COMPACTION_MARK in dto.system:
            return ProviderResponse(
                text="I looked it up and have what I need.", model="scripted-turn-compaction",
                tool_calls=None, tokens_input=None,
            )
        if _COMPACTION_MARK in dto.system:
            return ProviderResponse(
                text="## Now\nthe compacted checkpoint", model="scripted-thread-compaction",
                tool_calls=None, tokens_input=None,
            )
        if not self._made_its_call:
            self._made_its_call = True
            # ``id`` because every real client hands one with the call and the
            # step loop answers each call under it (``_dispatch_tools``); the
            # ``_delegates`` helper's shorthand leaves it out.
            return calls({**tool(FindToolsAbility.NAME, query=["Read"]), "id": "toolu_read_1"})
        if self._refusals:
            self._refusals -= 1
            raise ContextLimit("payload exceeds the model's maximum context length")
        return ProviderResponse(text="Done.", model="scripted-main", tool_calls=None, tokens_input=None)


def _pass_of(dto: ProviderApiRequest) -> str:
    if _TURN_COMPACTION_MARK in dto.system:
        return "turn compaction"
    if _COMPACTION_MARK in dto.system:
        return "thread compaction"
    return "turn"


def test_a_turn_compaction_and_a_thread_compaction_run_on_the_model_of_the_turn_they_shrink(
    authed_client: AuthedClient, models: tuple[int, int],
) -> None:
    """A reply in a thread set to the second model overruns its context: the
    fold of its own steps, and the thread fold it escalates to once those are
    gone, run on that model — not the default — and neither starts a thread of
    its own."""
    client, _db, _store = authed_client
    _default, other = models
    thread = _first_thread(client, other, "high")
    lanes = _Lanes(cast("_Answers", _OverrunProvider()), _pass_of)

    with _serving(lanes):
        _chat("a very long conversation", turn_id=thread).result()

    assert {provider_id for provider_id, _level in lanes.on("turn compaction")} == {other}
    assert {provider_id for provider_id, _level in lanes.on("thread compaction")} == {other}
    assert Thread.filter("channel", Channel.COMPACTION.value).get() == []
