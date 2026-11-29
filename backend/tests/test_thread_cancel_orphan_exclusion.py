# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""Feature tests for the cancelled-orphan exclusion added in the undo/cancel
rework: a cancel observed at ``MessageProcessor._step``'s checkpoint discards
the in-flight response before any reply row is stored, leaving a trailing,
reply-less user row behind. Two independent read paths must both hide it:

* ``GET /api/threads/<turn_id>`` (``TurnSerializerService``'s orphan drop)
  — the single-turn expand/refetch read.
* ``Transcript.recent_threads`` / ``Transcript.count_turns``
  (``Transcript._thread_query_filter``'s ``_CANCELLED_ORPHAN_HAVING``) — the
  collapsed thread feed.

Both must still show any REAL content a turn already wrote before the cancel
landed — only a turn whose entire content is the cancelled orphan disappears.

Drives the real ``TranscriptService``/``TurnExecutionService`` through real,
inertly-constructed ``MessageProcessor`` instances (mirrors the fork pattern in
``test_threads_serialize_turn.py``), the real Flask app for the REST read/cancel
(``authed_client``), and the real ``Transcript`` model classmethods for the
feed — all against the real, fully-migrated SQLite database. No mocks.
"""

import sqlite3

import pytest
from flask.testing import FlaskClient

from configs.channels.user import UserConfig
from controllers.message_processor import MessageProcessor
from models.thread import Thread
from models.transcript import Transcript
from models.turn_execution import TurnExecution

pytestmark = pytest.mark.unit

_CHANNEL = "user"


def _open_exchange(turn_id: int, question: str, answer: str) -> tuple[int, int]:
    """A real, settled user+assistant exchange written via the production
    services — the "already-answered" half of a turn a later reply forks
    into (mirrors the opener half of the fork pattern in
    ``test_threads_serialize_turn.py``). Returns (user_row_id, answer_row_id)."""
    mp = MessageProcessor(UserConfig(), turn_id, question)  # inert (I2)
    user_id = mp.transcript_service.append_input(mp.raw_input)
    mp.uid = user_id
    mp.current_transcript_id = user_id
    answer_id = mp.transcript_service.append_assistant(answer, settled=True)
    return user_id, answer_id


# ── (a) GET /api/threads/<turn_id> ───────────────────────────────────────────


def test_get_thread_drops_trailing_cancelled_orphan_but_keeps_prior_exchange(
    authed_client: tuple[FlaskClient, sqlite3.Connection, object],
) -> None:
    """A forked reply into an already-answered turn gets cancelled before any
    reply lands (the real ``DELETE`` endpoint, the FE stop button's own call).
    ``GET`` must still return the opener's real user+assistant content, but the
    reply-less trailing user row must be gone — never a dangling, unanswered
    bubble on refetch."""
    client, _db, _store = authed_client
    turn_id = 8301
    opener_user_id, opener_answer_id = _open_exchange(
        turn_id, "What's on my calendar today?", "You have no events today.",
    )

    reply = MessageProcessor(UserConfig(), turn_id, "Actually, add a 3pm meeting.")  # forked reply, inert (I2)
    reply_user_id = reply.transcript_service.append_input(reply.raw_input)
    reply.uid = reply_user_id
    reply.current_transcript_id = reply_user_id
    opened = reply.turn_execution_service.open()
    assert opened is not None  # sanity: the real open-row write succeeded

    cancel_resp = client.delete(f"/api/threads/{turn_id}")
    assert cancel_resp.status_code == 200
    assert cancel_resp.get_json()["result"]["cancelled"] is True

    get_resp = client.get(f"/api/threads/{turn_id}")
    assert get_resp.status_code == 200
    ids = [m["id"] for m in get_resp.get_json()["result"]["messages"]]

    assert str(opener_user_id) in ids
    assert str(opener_answer_id) in ids
    assert str(reply_user_id) not in ids


def test_get_thread_with_only_a_cancelled_orphan_returns_no_messages(
    authed_client: tuple[FlaskClient, sqlite3.Connection, object],
) -> None:
    """A single-exchange turn cancelled before any reply: the ENTIRE turn is
    the orphan, so ``GET`` returns it with messages stripped to empty rather
    than a lone, unanswered user bubble."""
    client, _db, _store = authed_client
    turn_id = 8302
    mp = MessageProcessor(UserConfig(), turn_id, "Send an email to Jane about the invoice.")  # inert (I2)
    user_id = mp.transcript_service.append_input(mp.raw_input)
    mp.uid = user_id
    mp.current_transcript_id = user_id
    opened = mp.turn_execution_service.open()
    assert opened is not None  # sanity: the real open-row write succeeded

    cancel_resp = client.delete(f"/api/threads/{turn_id}")
    assert cancel_resp.status_code == 200
    assert cancel_resp.get_json()["result"]["cancelled"] is True

    get_resp = client.get(f"/api/threads/{turn_id}")
    assert get_resp.status_code == 200
    assert get_resp.get_json()["result"]["messages"] == []


# ── (b) thread feed (recent_threads / count_turns) ──────────────────────────


def test_recent_threads_excludes_turn_whose_only_row_is_a_cancelled_orphan(
    db: sqlite3.Connection,
) -> None:
    """A turn whose only row is a cancelled, reply-less user message must not
    surface in the collapsed feed at all — it never became a real exchange."""
    assert db is not None  # fixture is taken for its binding side effect (real DB gateway)
    turn_id = 8401
    mp = MessageProcessor(UserConfig(), turn_id, "Cancel me before any reply.")  # inert (I2)
    mp.uid = mp.transcript_service.append_input(mp.raw_input)
    mp.current_transcript_id = mp.uid
    assert mp.turn_execution_service.open() is not None  # sanity: real open-row write
    cancelled = mp.turn_execution_service.cancel()
    assert cancelled is not None and cancelled.state == TurnExecution.CANCELLED  # sanity: real cancel

    threads = Transcript.recent_threads(_CHANNEL)

    assert turn_id not in [t.get("turn_id") for t in threads]
    assert Transcript.count_turns(_CHANNEL) == 0


def test_recent_threads_keeps_turn_with_real_exchange_despite_trailing_cancelled_orphan(
    db: sqlite3.Connection,
) -> None:
    """A turn that has at least one real, non-user row (an actual answer) must
    stay in the feed even when its LATEST exchange — a forked reply — was
    cancelled before it got its own answer: the turn is not empty, only its
    trailing reply is."""
    assert db is not None  # fixture is taken for its binding side effect (real DB gateway)
    turn_id = 8402
    _open_exchange(turn_id, "What's the weather?", "Sunny, 22C.")

    reply = MessageProcessor(UserConfig(), turn_id, "And tomorrow?")  # forked reply, inert (I2)
    reply.uid = reply.transcript_service.append_input(reply.raw_input)
    reply.current_transcript_id = reply.uid
    assert reply.turn_execution_service.open() is not None  # sanity: real open-row write
    cancelled = reply.turn_execution_service.cancel()
    assert cancelled is not None and cancelled.state == TurnExecution.CANCELLED  # sanity: real cancel

    threads = Transcript.recent_threads(_CHANNEL)

    assert turn_id in [t.get("turn_id") for t in threads]
    assert Transcript.count_turns(_CHANNEL) == 1


def _send_and_open(turn_id: int, message: str) -> MessageProcessor:
    """A plain (not joined) user message written into ``turn_id`` with its own
    execution opened through the production services."""
    mp = MessageProcessor(UserConfig(), turn_id, message)  # inert (I2)
    mp.uid = mp.transcript_service.append_input(mp.raw_input)
    mp.current_transcript_id = mp.uid
    assert mp.turn_execution_service.open() is not None  # sanity: real open-row write
    return mp


def test_recent_threads_keeps_turn_sent_again_after_cancel_while_new_execution_works(
    db: sqlite3.Connection,
) -> None:
    """The feed judges a turn by its LATEST execution: a message stopped before
    any reply and then sent again into the same turn is a live thread while the
    new execution works — an earlier cancelled execution must not hide it."""
    turn_id = 8403
    first = _send_and_open(turn_id, "Book a table for two.")
    cancelled = first.turn_execution_service.cancel()
    assert cancelled is not None and cancelled.state == TurnExecution.CANCELLED  # sanity: real cancel
    again = _send_and_open(turn_id, "Book a table for two at 8pm.")
    assert db.execute("SELECT joined FROM transcript WHERE id = ?", (again.uid,)).fetchone()[0] == 0

    threads = Transcript.recent_threads(_CHANNEL)

    assert turn_id in [t.get("turn_id") for t in threads]
    assert Transcript.count_turns(_CHANNEL) == 1


def test_recent_threads_ignores_cancel_on_another_channel_with_the_same_turn_id(
    db: sqlite3.Connection,
) -> None:
    """``turn_id`` counts per channel, so a delegate channel's cancelled turn
    carrying the same number must not hide this channel's working thread."""
    turn_id = 8404
    _send_and_open(turn_id, "Summarise my inbox.")
    db.execute(
        "INSERT INTO turn_executions (channel, turn_id, ended_at, state) "
        "VALUES ('delegate:web_search', ?, datetime('now'), 'cancelled')",
        (turn_id,),
    )
    db.commit()

    threads = Transcript.recent_threads(_CHANNEL)

    assert turn_id in [t.get("turn_id") for t in threads]
    assert Transcript.count_turns(_CHANNEL) == 1


def test_recent_threads_keeps_legacy_row_without_turn_id_beside_cancelled_orphan(
    db: sqlite3.Connection,
) -> None:
    """A row written before turns had ids carries a NULL ``turn_id`` and no
    execution; it is its own thread and stays in the feed while a cancelled
    orphan next to it is hidden."""
    db.execute(
        "INSERT INTO transcript (channel, role, content) VALUES (?, 'user', ?)",
        (_CHANNEL, "Remind me to call the dentist."),
    )
    db.commit()
    orphan = _send_and_open(8405, "Cancel me before any reply.")
    assert orphan.turn_execution_service.cancel() is not None  # sanity: real cancel

    threads = Transcript.recent_threads(_CHANNEL)

    assert [t.get("turn_id") for t in threads] == [None]
    assert Transcript.count_turns(_CHANNEL) == 1


# ── (c) thread feed search matches a thread_gist label ───────────


def test_recent_threads_search_matches_thread_gist_label_not_just_user_content(
    db: sqlite3.Connection,
) -> None:
    """``GET /api/threads/all?q=`` must find a thread by its (LLM-generated) gist
    label even when the raw user message never used the search term — e.g. a
    user typed "send an email to Jane about the invoice" but the gist labelled
    the thread "Testing and Debugging", and the user later searches "debug".
    A sibling thread with neither matching content nor a matching gist must
    stay excluded from every search, matched or not."""
    assert db is not None  # fixture is taken for its binding side effect (real DB gateway)
    gisted_turn_id = 8501
    plain_turn_id = 8502

    _open_exchange(gisted_turn_id, "Send an email to Jane about the invoice.", "Sent.")
    assert Thread.set_summary(_CHANNEL, gisted_turn_id, "Testing and Debugging")

    _open_exchange(plain_turn_id, "What's the weather tomorrow?", "Sunny, 22C.")

    # (1) matches via the gist only — user content never said "debug"
    debug_threads = Transcript.recent_threads(_CHANNEL, query="debug")
    debug_ids = [t.get("turn_id") for t in debug_threads]
    assert gisted_turn_id in debug_ids
    assert plain_turn_id not in debug_ids
    assert Transcript.count_turns(_CHANNEL, query="debug") == 1

    # (2) same thread also found via the other half of the gist ("Testing")
    test_threads = Transcript.recent_threads(_CHANNEL, query="test")
    test_ids = [t.get("turn_id") for t in test_threads]
    assert gisted_turn_id in test_ids
    assert plain_turn_id not in test_ids
    assert Transcript.count_turns(_CHANNEL, query="test") == 1

    # (3) a term present in neither content nor gist excludes both threads
    none_threads = Transcript.recent_threads(_CHANNEL, query="zzz_no_match")
    none_ids = [t.get("turn_id") for t in none_threads]
    assert gisted_turn_id not in none_ids
    assert plain_turn_id not in none_ids
    assert Transcript.count_turns(_CHANNEL, query="zzz_no_match") == 0
