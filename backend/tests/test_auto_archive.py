# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""Feature tests: the Brain's auto-archive setting and the hourly idle sweep.

``GET/POST /api/settings/auto-archive`` read and write how long a thread may sit
with nothing happening before Chalie archives it. The window is one of seven
choices (1, 3, 5, 7, 14, 30 or 90 days) and anything else is a 422; ``null``
removes the setting row, and the row's absence IS the off state. The hourly
:class:`~cron.jobs.auto_archive.AutoArchiveJob` acts on that window: one pass
archives every unarchived thread of the home thread list whose newest activity
— newest of its transcript rows and of the ``tool_calls`` rows anchored to them
— is older than the cutoff, and skips any thread the shared archive rule refuses
(its own turn working, or a subagent still owing it an answer) and every thread
of a ``delegate:*`` channel, which the list never shows.

Drives the real Flask app (``authed_client``), the real job through its own
``_run`` work hook, the real ``TranscriptService`` writes through an inertly-
constructed ``MessageProcessor``, and the real ``Thread``/``Transcript``/
``ToolCall`` rows — all against the real, fully-migrated SQLite database. No
mocks.
"""

import sqlite3
from typing import cast

import pytest
from flask.testing import FlaskClient

from configs.channels.user import UserConfig
from controllers.message_processor import MessageProcessor
from cron.jobs.auto_archive import AutoArchiveJob
from models.thread import Thread
from models.tool_call import ToolCall
from models.transcript import Transcript

pytestmark = pytest.mark.unit

_USER = "user"
_DELEGATE = "delegate:web_search:12"

AuthedClient = tuple[FlaskClient, sqlite3.Connection, object]


# ── seeding ──────────────────────────────────────────────────────────────────


def _user_thread(turn_id: int, question: str, answer: str) -> int:
    """A real, settled user+assistant exchange in thread ``turn_id``, written
    through the production transcript writes; returns its ``threads`` row id."""
    mp = MessageProcessor(UserConfig(), turn_id, question)  # inert (I2)
    mp.uid = mp.transcript_service.append_input(mp.raw_input)
    mp.current_transcript_id = mp.uid
    mp.transcript_service.append_assistant(answer, settled=True)
    thread = Thread.of(_USER, turn_id)
    assert thread is not None, f"turn {turn_id} has no thread"
    return cast("int", thread.id)


def _subagent_thread(turn_id: int) -> int:
    """A thread of a subagent's own channel: a ``threads`` row the home thread
    list never shows, holding two transcript rows of its own. Returns its row id."""
    thread_id = Thread.ensure(_DELEGATE, turn_id)
    Transcript(
        channel=_DELEGATE, role="user", content="Find the bridge news.", turn_id=turn_id,
        thread_id=thread_id, settled=0, xml_migrated=1,
    ).save()
    Transcript(
        channel=_DELEGATE, role="assistant", content="Here it is.", turn_id=turn_id,
        thread_id=thread_id, settled=1, xml_migrated=1,
    ).save()
    return thread_id


def _age_thread(db: sqlite3.Connection, thread_id: int, days: int) -> None:
    """Age every transcript row of one thread together."""
    db.execute(
        "UPDATE transcript SET created_at = datetime('now', ?) WHERE thread_id = ?",
        (f"-{days} days", thread_id),
    )


def _tool_call_on(db: sqlite3.Connection, transcript_id: int, age: str) -> None:
    """A settled ``tool_calls`` row anchored to ``transcript_id``, stamped
    ``age`` ago (a SQLite modifier such as ``-1 days``) in the form the tool-call
    writer really stores — ``utc_now().isoformat()``, ``T`` separator and
    ``+00:00`` suffix — not the column DEFAULT's space-separated form."""
    call = ToolCall(
        transcript_id=transcript_id, tool_name="web_search", params="{}", result="Bridge news.",
        summary="Searched the web", state=ToolCall.DONE,
    ).save()
    db.execute(
        "UPDATE tool_calls SET created_at = strftime('%Y-%m-%dT%H:%M:%f+00:00', 'now', ?) WHERE id = ?",
        (age, cast("int", call.id)),
    )


# ── the routes ───────────────────────────────────────────────────────────────


def _days_read(client: FlaskClient) -> object:
    """What GET answers as ``days`` — an int, or None while the sweep is off."""
    resp = client.get("/api/settings/auto-archive")
    assert resp.status_code == 200, resp.get_data(as_text=True)
    return cast("dict[str, object]", cast("dict[str, object]", resp.get_json())["result"])["days"]


def _days_posted(client: FlaskClient, days: object) -> tuple[int, object]:
    """POST a window; returns ``(status, the days the route answers back)``."""
    resp = client.post("/api/settings/auto-archive", json={"days": days})
    body = resp.get_json()
    answer = None if not isinstance(body, dict) else cast("dict[str, object]", body).get("result")
    posted = None if not isinstance(answer, dict) else cast("dict[str, object]", answer).get("days")
    return resp.status_code, posted


def _is_archived(channel: str, turn_id: int) -> bool:
    thread = Thread.of(channel, turn_id)
    assert thread is not None, f"turn {turn_id} of {channel} has no thread"
    return bool(thread.archived)


# ── the setting over the wire ────────────────────────────────────────────────


def test_the_window_reads_none_until_it_is_set(authed_client: AuthedClient) -> None:
    """Off is the absence of a setting row, so a fresh install answers null."""
    client, db, _store = authed_client
    assert db is not None  # fixture is taken for its binding side effect (real DB gateway)
    assert _days_read(client) is None


def test_posting_a_window_is_answered_and_read_back(authed_client: AuthedClient) -> None:
    """POST reports the window it stored; GET reads the same one back."""
    client, _db, _store = authed_client

    assert _days_posted(client, 30) == (200, 30)
    assert _days_read(client) == 30

    assert _days_posted(client, 1) == (200, 1)
    assert _days_read(client) == 1


def test_a_window_outside_the_choices_is_refused_and_changes_nothing(authed_client: AuthedClient) -> None:
    """Only the seven choices are accepted: a day count nobody offers, a string,
    and zero are each a 422, and the stored window stays as it was."""
    client, _db, _store = authed_client
    assert _days_posted(client, 7)[0] == 200  # sanity: a choice is taken

    for rejected in (2, 0, "7", 7.5):
        assert _days_posted(client, rejected)[0] == 422, f"{rejected!r} was not refused"

    assert _days_read(client) == 7


def test_posting_null_clears_the_window(authed_client: AuthedClient) -> None:
    """Null removes the row, so GET is back to null and no stored value is left
    pretending to mean off."""
    client, db, _store = authed_client
    assert _days_posted(client, 3) == (200, 3)
    assert _days_read(client) == 3

    assert _days_posted(client, None) == (200, None)
    assert _days_read(client) is None
    assert db.execute("SELECT COUNT(*) FROM settings WHERE key = 'auto_archive_days'").fetchone()[0] == 0


# ── the hourly sweep ─────────────────────────────────────────────────────────


def test_the_sweep_archives_only_threads_past_the_chosen_window(authed_client: AuthedClient) -> None:
    """A thread idle 8 days is left by a 14-day window and archived by a 7-day
    one; a thread active 3 days ago is left by both, and the archived thread
    leaves the thread list."""
    client, db, _store = authed_client
    idle = _user_thread(8701, "What's on my calendar today?", "You have no events today.")
    recent = _user_thread(8702, "Remind me to call the plumber.", "Noted.")
    _age_thread(db, idle, 8)
    _age_thread(db, recent, 3)

    assert _days_posted(client, 14)[0] == 200
    assert AutoArchiveJob()._run() == "days=14 archived=0"
    assert not _is_archived(_USER, 8701)
    assert not _is_archived(_USER, 8702)

    assert _days_posted(client, 7)[0] == 200
    assert AutoArchiveJob()._run() == "days=7 archived=1"
    assert _is_archived(_USER, 8701)
    assert not _is_archived(_USER, 8702)
    assert Transcript.count_turns(_USER, archived=True) == 1
    assert Transcript.count_turns(_USER, archived=False) == 1


def test_the_sweep_leaves_a_thread_whose_only_recent_row_is_a_tool_call(authed_client: AuthedClient) -> None:
    """A thread's tool call is activity even when its transcript rows are old:
    the newest ``created_at`` of either table decides, so this one stays. A
    thread beside it with no such call is archived by the same pass."""
    client, db, _store = authed_client
    worked = _user_thread(8711, "Search the web for bridge news.", "Searching for it.")
    idle = _user_thread(8712, "What's the weather?", "Sunny, 22C.")
    _age_thread(db, worked, 8)
    _age_thread(db, idle, 8)
    _tool_call_on(db, cast("int", Transcript.last_id(_USER, 8711)), "-1 days")

    assert _days_posted(client, 7)[0] == 200
    assert AutoArchiveJob()._run() == "days=7 archived=1"

    assert not _is_archived(_USER, 8711)
    assert _is_archived(_USER, 8712)


def test_a_tool_call_just_past_the_window_does_not_keep_its_thread(authed_client: AuthedClient) -> None:
    """A tool call one minute older than the window is old activity, though it
    falls on the cutoff's own day: its stored ``T``-separated stamp must compare
    by time, not sort after the cutoff's space-separated form as raw text."""
    client, db, _store = authed_client
    thread = _user_thread(8713, "Search the web for bridge news.", "Searching for it.")
    _age_thread(db, thread, 8)
    _tool_call_on(db, cast("int", Transcript.last_id(_USER, 8713)), "-10081 minutes")

    assert _days_posted(client, 7)[0] == 200
    assert AutoArchiveJob()._run() == "days=7 archived=1"
    assert _is_archived(_USER, 8713)


def test_the_sweep_leaves_a_thread_whose_turn_is_still_working(authed_client: AuthedClient) -> None:
    """The sweep honours the endpoint's refusal: a thread whose own turn is
    still running is skipped however old its rows are, and stays in the list."""
    client, db, _store = authed_client
    working = MessageProcessor(UserConfig(), 8721, "Compare three laptops for me.")  # inert (I2)
    working.uid = working.transcript_service.append_input(working.raw_input)
    working.current_transcript_id = working.uid
    assert working.turn_execution_service.open() is not None  # sanity: a real, open execution row
    opened = Thread.of(_USER, 8721)
    assert opened is not None  # sanity: its input row made the thread
    _age_thread(db, cast("int", opened.id), 8)

    assert _days_posted(client, 7)[0] == 200
    assert AutoArchiveJob()._run() == "days=7 archived=0"

    assert not _is_archived(_USER, 8721)
    assert Transcript.count_turns(_USER, archived=False) == 1


def test_the_sweep_leaves_a_thread_of_a_subagent_channel(authed_client: AuthedClient) -> None:
    """A subagent's turn has a ``threads`` row too, but the home thread list
    never shows it, so the sweep never archives it — while a chat thread idle for
    the same length of time in the same pass is archived."""
    client, db, _store = authed_client
    subagent = _subagent_thread(8731)
    idle = _user_thread(8732, "Draft the invoice for March.", "Drafted.")
    _age_thread(db, subagent, 400)
    _age_thread(db, idle, 8)

    assert _days_posted(client, 7)[0] == 200
    assert AutoArchiveJob()._run() == "days=7 archived=1"

    assert not _is_archived(_DELEGATE, 8731)
    assert _is_archived(_USER, 8732)


def test_the_sweep_does_nothing_while_the_window_is_off(authed_client: AuthedClient) -> None:
    """No setting row, no sweep: a thread idle for over a year stays in the list."""
    client, db, _store = authed_client
    idle = _user_thread(8741, "Plan my trip to Lisbon.", "Here is a plan.")
    _age_thread(db, idle, 400)

    assert _days_read(client) is None
    assert AutoArchiveJob()._run() == "days=None archived=0"

    assert not _is_archived(_USER, 8741)
    assert Transcript.count_turns(_USER, archived=False) == 1
