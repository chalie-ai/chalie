# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""Feature tests: a thread is named after its first answer.

When a thread's first turn completes, Chalie asks the model for a terse label
built from the thread's opening message and its first reply, and stores it on
the thread, so the thread list shows it in place of the opening words. A thread
whose first label came back empty is named on its next completed run, still
from its opening exchange, and a thread that has a label keeps it through
every later run.

Drives the real send endpoint, the real ``MessageProcessor`` turn and the label
call it launches when the turn ends, the real label prompt, ``GistService`` and
the real thread list read, against the real migrated SQLite database. The only
substitution is the LLM network boundary: the join tests' scripted double, with
each label call answered from a script of its own.
"""

import sqlite3
from collections.abc import Iterator
from typing import cast

import pytest
from flask.testing import FlaskClient

import services.provider_service as provider_service
from controllers.message_processor import _EMPTY_COMPLETION_STEER_LIMIT
from models.provider_response import ProviderResponse
from models.thread import Thread
from services.provider_api import ProviderApiRequest
from tests.helpers import is_label_request
from tests.test_turn_join import _drain, _opened, _post, _Provider, _say

pytestmark = pytest.mark.unit

_CHANNEL = "user"

AuthedClient = tuple[FlaskClient, sqlite3.Connection, object]


class _Naming(_Provider):
    """The join tests' double, with each label call answered from ``labels``
    and its prompt kept in ``label_prompts``. Past its script a label call
    answers empty, which stores no label."""

    def __init__(self) -> None:
        super().__init__()
        self.labels: list[str] = []
        self.label_prompts: list[str] = []

    def send(self, dto: ProviderApiRequest) -> ProviderResponse:
        if is_label_request(dto):
            with self._lock:
                self.label_prompts.append(str(dto.messages[0]["content"]))
                label = self.labels.pop(0) if self.labels else ""
            return ProviderResponse(text=label, model="scripted-label", tool_calls=None)
        return super().send(dto)


@pytest.fixture
def naming(chat_provider: sqlite3.Connection, monkeypatch: pytest.MonkeyPatch) -> Iterator[_Naming]:
    double = _Naming()
    monkeypatch.setattr(provider_service, "build_client", lambda *_a, **_k: double)
    yield double
    double.release.set()  # a failed test must not strand a parked drive thread
    _drain()


def _new_thread(client: FlaskClient, naming: _Naming, text: str, answer: str) -> int:
    """Send a new thread, run its first turn to the end, and return its id."""
    naming.script(_say(answer))
    turn_id = cast("int", _opened(_post(client, -1, text))["turn_id"])
    _drain()
    return turn_id


def _reply(client: FlaskClient, naming: _Naming, turn_id: int, text: str, answer: str) -> None:
    """Send a message into thread ``turn_id`` and run that turn to the end."""
    naming.script(_say(answer))
    _opened(_post(client, turn_id, text))
    _drain()


def _listed_label(client: FlaskClient, turn_id: int) -> object:
    """The label the thread list shows for thread ``turn_id``."""
    resp = client.get("/api/threads/all", query_string={"type": "user"})
    assert resp.status_code == 200, resp.get_data(as_text=True)
    threads = cast("list[dict[str, object]]", cast("dict[str, object]", resp.get_json())["result"])
    [thread] = [t for t in threads if t["turn_id"] == turn_id]
    return thread["gist"]


def _label(turn_id: int) -> str | None:
    thread = Thread.of(_CHANNEL, turn_id)
    assert thread is not None, f"turn {turn_id} has no thread"
    return thread.summary


def test_a_new_thread_is_named_from_its_opening_message_and_first_reply(
    authed_client: AuthedClient, naming: _Naming,
) -> None:
    client, _db, _store = authed_client
    naming.labels = ["Capital of France"]

    turn_id = _new_thread(client, naming, "What is the capital of France?", "Paris is the capital of France.")

    [prompt] = naming.label_prompts
    assert "What is the capital of France?" in prompt
    assert "Paris is the capital of France." in prompt
    assert prompt.index("## Opening Message") < prompt.index("What is the capital of France?")
    assert prompt.index("## First Reply") < prompt.index("Paris is the capital of France.")
    assert _label(turn_id) == "Capital of France"
    assert _listed_label(client, turn_id) == "Capital of France"


def test_a_thread_whose_first_label_came_back_empty_is_named_on_its_next_answer(
    authed_client: AuthedClient, naming: _Naming,
) -> None:
    """The retry still names the thread's opening exchange, never the latest
    one."""
    client, _db, _store = authed_client
    # An empty answer is steered before the label call gives up, so the first
    # call stays empty through every try.
    tries = _EMPTY_COMPLETION_STEER_LIMIT + 1
    naming.labels = [""] * tries + ["Capital of France"]
    turn_id = _new_thread(client, naming, "What is the capital of France?", "Paris is the capital of France.")
    assert len(naming.label_prompts) == tries  # sanity: the first call used every try
    assert _label(turn_id) is None  # sanity: the empty first label stored nothing

    _reply(client, naming, turn_id, "And of Germany?", "Berlin is the capital of Germany.")

    assert len(naming.label_prompts) == tries + 1
    retry = naming.label_prompts[-1]
    assert "What is the capital of France?" in retry
    assert "Paris is the capital of France." in retry
    assert "And of Germany?" not in retry
    assert "Berlin is the capital of Germany." not in retry
    assert _label(turn_id) == "Capital of France"
    assert _listed_label(client, turn_id) == "Capital of France"


def test_a_named_thread_keeps_its_name_through_later_answers(
    authed_client: AuthedClient, naming: _Naming,
) -> None:
    client, _db, _store = authed_client
    naming.labels = ["Capital of France", "German Capital"]
    turn_id = _new_thread(client, naming, "What is the capital of France?", "Paris is the capital of France.")
    assert _label(turn_id) == "Capital of France"  # sanity: named after the first answer

    _reply(client, naming, turn_id, "And of Germany?", "Berlin is the capital of Germany.")

    assert len(naming.label_prompts) == 1
    assert naming.labels == ["German Capital"]
    assert _label(turn_id) == "Capital of France"
    assert _listed_label(client, turn_id) == "Capital of France"
