# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""Feature tests: a thread's name is the user's, and the label writer yields to it.

``POST /api/threads/rename/<turn_id>`` with ``{"name": "..."}`` stores the name
as the thread's label — the text the thread list row and the open view both
show — after trimming it. A name is kept whole up to the word ceiling every
generated label keeps to (``MAX_SUMMARY_WORDS``); an empty name, or one over
that ceiling, is refused (422) rather than quietly shortened, and a thread that
does not exist is a 404. A generated label never overwrites a name the user
gave the thread: the real writer names an unnamed thread and nothing else, and
an over-long generated label — unlike an over-long user name — is trimmed to its
first ten words on the way in.

Drives the real Flask app (``authed_client``), the real ``TranscriptService``
through real, inertly-constructed ``MessageProcessor`` instances, the real
``GistService`` writer on the real ``ThreadGistConfig`` channel and the real
thread list read — all against the real, fully-migrated SQLite database. No
mocks.
"""

import sqlite3
from typing import cast

import pytest
from flask.testing import FlaskClient

from configs.channels import ThreadGistConfig
from configs.channels.user import UserConfig
from controllers.message_processor import MessageProcessor
from models.thread import Thread
from services.gist_service import MAX_SUMMARY_WORDS, GistService

pytestmark = pytest.mark.unit

_CHANNEL = "user"

AuthedClient = tuple[FlaskClient, sqlite3.Connection, object]

#: A name of exactly the ceiling, and the same name one word over it.
_TEN_WORD_NAME = "Quarterly report drafting notes for the March board meeting review"
_ELEVEN_WORD_NAME = f"{_TEN_WORD_NAME} summary"

#: A generated label two words over the ceiling, which the writer trims.
_TWELVE_WORD_LABEL = "Summarising the quarterly report drafting notes for the March board meeting review"


def _exchange(turn_id: int, question: str, answer: str) -> MessageProcessor:
    """A real, settled user+assistant exchange in thread ``turn_id``, written
    through the production transcript writes."""
    mp = MessageProcessor(UserConfig(), turn_id, question)  # inert (I2)
    mp.uid = mp.transcript_service.append_input(mp.raw_input)
    mp.current_transcript_id = mp.uid
    mp.transcript_service.append_assistant(answer, settled=True)
    return mp


def _writer() -> GistService:
    """The real label writer, on an inertly-constructed gist processor (I2) —
    the same construction ``_persist_gist`` uses to store a generated label."""
    return GistService(MessageProcessor(ThreadGistConfig()))


def _gist(client: FlaskClient, turn_id: int) -> object:
    """The label the thread list row of ``turn_id`` shows (None while unnamed)."""
    resp = client.get("/api/threads/all", query_string={"type": "user"})
    assert resp.status_code == 200, resp.get_data(as_text=True)
    threads = cast("list[dict[str, object]]", cast("dict[str, object]", resp.get_json())["result"])
    [thread] = [t for t in threads if t["turn_id"] == turn_id]
    return thread["gist"]


def _rename(client: FlaskClient, turn_id: int, name: str) -> dict[str, object]:
    resp = client.post(f"/api/threads/rename/{turn_id}", json={"name": name})
    assert resp.status_code == 200, resp.get_data(as_text=True)
    return cast("dict[str, object]", cast("dict[str, object]", resp.get_json())["result"])


def _refused(client: FlaskClient, turn_id: int, name: str) -> None:
    resp = client.post(f"/api/threads/rename/{turn_id}", json={"name": name})
    assert resp.status_code == 422, resp.get_data(as_text=True)


# ── the name the user gives is stored as the thread shows it ──────────────────


def test_renaming_a_thread_stores_the_trimmed_name_and_the_list_shows_it(authed_client: AuthedClient) -> None:
    client, _db, _store = authed_client
    _exchange(8701, "Help me draft the quarterly report.", "Which section do you want first?")
    assert _gist(client, 8701) is None  # sanity: unnamed until the user names it

    assert _rename(client, 8701, "  Quarterly report drafting  ") == {
        "turn_id": 8701,
        "gist": "Quarterly report drafting",
    }

    assert _gist(client, 8701) == "Quarterly report drafting"


def test_a_name_at_the_word_ceiling_is_stored_whole(authed_client: AuthedClient) -> None:
    assert len(_TEN_WORD_NAME.split()) == MAX_SUMMARY_WORDS  # sanity: exactly the ceiling
    client, _db, _store = authed_client
    _exchange(8711, "Set a reminder for every board meeting this year.", "How much notice do you want?")

    _rename(client, 8711, _TEN_WORD_NAME)

    assert _gist(client, 8711) == _TEN_WORD_NAME


# ── refusals ─────────────────────────────────────────────────────────────────


def test_a_name_over_the_word_ceiling_is_refused_and_the_label_is_unchanged(authed_client: AuthedClient) -> None:
    """A rename is an explicit edit, so an over-long name is refused outright —
    never shortened behind the user's back, and never half-written."""
    assert len(_ELEVEN_WORD_NAME.split()) == MAX_SUMMARY_WORDS + 1  # sanity: one word over
    client, _db, _store = authed_client
    _exchange(8721, "Track the notes from our standup calls.", "I'll keep them per call.")
    assert Thread.set_summary(_CHANNEL, 8721, "Original name")

    _refused(client, 8721, _ELEVEN_WORD_NAME)

    assert _gist(client, 8721) == "Original name"


def test_an_empty_or_whitespace_only_name_is_refused(authed_client: AuthedClient) -> None:
    client, _db, _store = authed_client
    _exchange(8731, "Summarise my inbox every morning.", "Which folders count?")

    _refused(client, 8731, "")
    _refused(client, 8731, "   \t ")

    assert _gist(client, 8731) is None  # nothing was written


def test_renaming_a_thread_that_does_not_exist_is_a_404(authed_client: AuthedClient) -> None:
    client, _db, _store = authed_client
    _exchange(8741, "Hello.", "Hi.")

    missing = client.post("/api/threads/rename/8799", json={"name": "A name"})

    assert missing.status_code == 404, missing.get_data(as_text=True)
    assert Thread.of(_CHANNEL, 8799) is None  # the miss created no thread
    assert _gist(client, 8741) is None  # nothing else was touched


# ── the generated label yields to the user's name ────────────────────────────


def test_a_generated_label_never_replaces_a_name_the_user_gave_the_thread(authed_client: AuthedClient) -> None:
    """The label for a thread is generated after its first answer, so it can
    land after the user has already named the thread. The user's name wins."""
    client, _db, _store = authed_client
    _exchange(8751, "Track my water intake through the day.", "Log a glass whenever you tell me.")
    _rename(client, 8751, "My own name")

    assert _writer().upsert(_CHANNEL, 8751, "Generated label") is False

    assert _gist(client, 8751) == "My own name"


def test_a_generated_label_names_an_unnamed_thread_trimmed_to_the_word_ceiling(authed_client: AuthedClient) -> None:
    """A generated label is not an explicit edit, so the one over-long label is
    shortened rather than refused — but only down to the same ceiling."""
    assert len(_TWELVE_WORD_LABEL.split()) == MAX_SUMMARY_WORDS + 2  # sanity: two words over
    client, _db, _store = authed_client
    _exchange(8761, "Keep a note of every book I mention.", "I'll collect them as we go.")
    assert _gist(client, 8761) is None  # sanity: unnamed

    assert _writer().upsert(_CHANNEL, 8761, _TWELVE_WORD_LABEL) is True

    assert _gist(client, 8761) == "Summarising the quarterly report drafting notes for the March board"
