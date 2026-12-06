"""Feature tests: a waiting message can be rewritten until the lane takes it.

A message sent into a busy lane waits in the message queue as one row per
(channel, role, thread_id). While that row waits its author can replace its text
through ``POST /api/threads/edit/<turn_id>``: the row is changed in place, the
text the drained turn opens with is the edited one, and everything else the row
carries — its id and its documents — stays. Once the drain has taken the row the
text is already the assistant's to answer, so the edit is a 409 rather than a
rewrite of a turn in flight; empty text is a 400. Only the person's own row is
editable: another sender waiting on the same lane is left alone.

Everything is real. The real send endpoint puts the row in the queue, the real
drain (``MessageProcessor._drain_lane``, run by the spine when the working turn
ends) takes it, and the assertions are on the queue table, the queue read and the
transcript rows, against a real migrated SQLite database. The only substitution
is the LLM network boundary (``services.provider_service.build_client``), the
seam every turn-driving test uses, with the provider double and the lane helpers
shared with the turn feature tests.
"""

import json
import sqlite3
from collections.abc import Iterator
from typing import cast

import pytest
from flask.testing import FlaskClient
from werkzeug.test import TestResponse

import services.provider_service as provider_service
from models.message_queue import MessageQueue
from models.thread import Thread
from services.database import Database
from services.message_queue_service import MessageQueueService

from tests.test_turn_join import (
    AuthedClient,
    _Provider,
    _drain,
    _label_thread,
    _post,
    _queued_texts,
    _result,
    _say,
    _start_working_turn,
    _texts,
)

pytestmark = pytest.mark.unit

_CHANNEL = "user"

# The person's first question, the text they send into the busy lane, and the
# text they change it to before the lane gets to it.
_QUESTION = "plan my week"
_WAITING = "book the aisle seat"
_EDITED = "book the window seat instead"


@pytest.fixture
def provider(chat_provider: sqlite3.Connection, monkeypatch: pytest.MonkeyPatch) -> Iterator[_Provider]:
    double = _Provider()
    monkeypatch.setattr(provider_service, "build_client", lambda *_a, **_k: double)
    yield double
    double.release.set()  # a failed test must not strand a parked drive thread
    _drain()


def _edit(client: FlaskClient, turn_id: int, message: str) -> TestResponse:
    """``POST /api/threads/edit/<turn_id>`` on the chat surface's channel."""
    return client.post(
        f"/api/threads/edit/{turn_id}", query_string={"type": "user"}, json={"message": message},
    )


def _row(turn_id: int, role: str = "user") -> MessageQueue:
    """The row waiting on this thread's lane for ``role``, whoever sent it."""
    row = MessageQueue.waiting(_CHANNEL, role, turn_id)
    assert row is not None, f"nothing waiting as {role} on thread {turn_id}"
    return row


def _row_id(turn_id: int, role: str = "user") -> int:
    """The id of the waiting row on the thread's lane — the identity a waiting
    caller's future is keyed by."""
    return cast("int", _row(turn_id, role).id)


def _waiting_lane(client: FlaskClient, provider: _Provider) -> tuple[int, int]:
    """A thread with a turn working and one message of the person's waiting on
    its lane, as ``(turn_id, queue_row_id)``."""
    provider.script(_say("First answer."))
    opened = _start_working_turn(client, provider, _QUESTION)
    turn_id = cast("int", opened["turn_id"])
    _label_thread(turn_id)
    assert _result(_post(client, turn_id, _WAITING))["queued"] is True
    return turn_id, _row_id(turn_id)


def test_an_edit_while_the_message_waits_is_the_text_the_turn_opens_with(
    authed_client: AuthedClient, provider: _Provider,
) -> None:
    """The lane is busy, so the person's message waits, and they rewrite it. The
    queue read shows the new text and the queue row is the same row — its id is
    what a waiting caller's future is keyed by, so a delete and reinsert would
    orphan it. When the lane frees, the turn opens with the edited text and never
    with the text that was sent."""
    client, _db, _store = authed_client
    turn_id, row_id = _waiting_lane(client, provider)

    result = _result(_edit(client, turn_id, _EDITED))

    assert result == {"turn_id": turn_id, "message": _EDITED}
    assert _queued_texts(client) == [(turn_id, _EDITED)]
    assert _row_id(turn_id) == row_id, "an edit must UPDATE the waiting row in place"

    provider.release.set()
    _drain()

    assert _texts(turn_id) == [_QUESTION, _EDITED], "the drained turn opens with the edited text"
    assert _queued_texts(client) == []


def test_an_edit_after_the_lane_took_the_message_is_a_conflict(
    authed_client: AuthedClient, provider: _Provider,
) -> None:
    """The working turn ends and the drain takes the waiting row to open a turn
    of its own. Editing that message now is a 409 that says why — the text is
    already the assistant's to answer, and the input row it wrote is not
    rewritten behind the surface's back."""
    client, _db, _store = authed_client
    turn_id, _row_id = _waiting_lane(client, provider)
    provider.release.set()
    _drain()
    assert _texts(turn_id) == [_QUESTION, _WAITING]

    resp = _edit(client, turn_id, _EDITED)

    assert resp.status_code == 409, resp.get_data(as_text=True)
    assert "already started" in str(cast("dict[str, object]", resp.get_json())["error"])
    assert MessageQueue.waiting(_CHANNEL, "user", turn_id) is None
    assert _texts(turn_id) == [_QUESTION, _WAITING]


def test_an_empty_edit_is_refused_and_the_message_keeps_its_text(
    authed_client: AuthedClient, provider: _Provider,
) -> None:
    """Blank text — spaces, or nothing at all — is a 400: a turn with no input is
    not a thing a thread can answer. The waiting row keeps the text it had, so
    the surface that sent the blank is the one that has to fix it."""
    client, _db, _store = authed_client
    turn_id, row_id = _waiting_lane(client, provider)

    for blank in ("   ", ""):
        resp = _edit(client, turn_id, blank)
        assert resp.status_code == 400, resp.get_data(as_text=True)
        assert _queued_texts(client) == [(turn_id, _WAITING)]
    assert _row_id(turn_id) == row_id


def test_the_documents_on_a_waiting_message_stay_attached_through_an_edit(
    authed_client: AuthedClient,
) -> None:
    """The edit replaces the text and nothing else: the documents the message
    carried, the time it started waiting and whether it is hidden are still the
    row's, so the lane takes the same row with the same attachments — only
    saying something else. The row goes in through
    ``MessageQueueService.enqueue``, the queue's own write door, because the send
    endpoint carries documents as uploads."""
    client, _db, _store = authed_client
    turn_id = Thread.ensure(_CHANNEL, 4242)
    documents = ["documents/invoice.pdf", "documents/plan.md"]
    with Database.transaction():
        MessageQueueService.enqueue(_CHANNEL, "user", turn_id, _WAITING, files=documents)
    before = _row(turn_id)
    attached = (before.files, before.time, before.hidden)

    result = _result(_edit(client, turn_id, _EDITED))

    assert result["message"] == _EDITED
    edited = _row(turn_id)
    assert json.loads(str(edited.files)) == documents
    assert (edited.files, edited.time, edited.hidden) == attached


def test_another_sender_s_waiting_row_on_the_lane_is_not_editable(
    authed_client: AuthedClient,
) -> None:
    """A lane holds one row per sender. The person's Edit addresses their own row
    only: with nothing of theirs waiting, the edit is the same 409 and the other
    sender's waiting text stands untouched."""
    client, _db, _store = authed_client
    turn_id = Thread.ensure(_CHANNEL, 4343)
    with Database.transaction():
        MessageQueueService.enqueue(_CHANNEL, "schedule", turn_id, "stand-up notes")

    resp = _edit(client, turn_id, _EDITED)

    assert resp.status_code == 409, resp.get_data(as_text=True)
    assert _row(turn_id, role="schedule").message == "stand-up notes"
