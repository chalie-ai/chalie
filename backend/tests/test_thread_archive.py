# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""Feature tests: archiving a thread hides it from the thread list and stops
nothing.

``POST /api/threads/archive/<turn_id>`` with ``{"archived": true}`` moves a
thread from the list (``/api/threads/all?archived=0``) to the Archived list
(``?archived=1``); ``{"archived": false}`` brings it back. Leaving the filter
out lists both, so a search finds archived threads too. An archived thread is
dead, though: a message into it — the user's next one, an agent's late answer —
is refused (``ThreadArchived``) and one already queued on it is dropped, so
nothing brings it back but restoring it. A label landing on the thread is not a
row, so it leaves the thread where the user put it. While the thread's own turn
works, or a subagent it spawned works, archiving is refused with a 409 and the
thread stays unarchived.

Drives the real Flask app (``authed_client``), the real ``TranscriptService``
through real, inertly-constructed ``MessageProcessor`` instances, the real
``Transcript`` feed reads and the real migration runner — all against the
real, fully-migrated SQLite database. No mocks.
"""

import sqlite3
from typing import cast

import pytest
from flask.testing import FlaskClient

from abilities.message_subagent import awaits_reply
from abilities.web_search import WebSearchAbility
from configs.channels.user import UserConfig
from controllers.message_processor import MessageProcessor
from exceptions import ThreadArchived
from migrations.migration_026_threads_archived import needed
from migrations.runner import run_all
from models.agent import Agent
from models.thread import Thread
from models.transcript import Transcript
from services.database import Database
from services.file_mapper_service import FileMapperService

pytestmark = pytest.mark.unit

_CHANNEL = "user"

AuthedClient = tuple[FlaskClient, sqlite3.Connection, object]


def _exchange(turn_id: int, question: str, answer: str) -> MessageProcessor:
    """A real, settled user+assistant exchange in thread ``turn_id``, written
    through the production transcript writes."""
    mp = MessageProcessor(UserConfig(), turn_id, question)  # inert (I2)
    mp.uid = mp.transcript_service.append_input(mp.raw_input)
    mp.current_transcript_id = mp.uid
    mp.transcript_service.append_assistant(answer, settled=True)
    return mp


def _feed(client: FlaskClient, archived: str | None = "0") -> tuple[list[int], int]:
    """The thread list through the real endpoint, as ``(turn ids, total)``:
    the active list by default, ``"1"`` the archived one, None unfiltered."""
    args = {"type": "user"} if archived is None else {"type": "user", "archived": archived}
    resp = client.get("/api/threads/all", query_string=args)
    assert resp.status_code == 200, resp.get_data(as_text=True)
    body = cast("dict[str, object]", resp.get_json())
    threads = cast("list[dict[str, object]]", body["result"])
    total = cast("dict[str, int]", body["pagination"])["total"]
    return [cast("int", t["turn_id"]) for t in threads], total


def _archive(client: FlaskClient, turn_id: int, archived: bool) -> dict[str, object]:
    resp = client.post(f"/api/threads/archive/{turn_id}", json={"archived": archived})
    assert resp.status_code == 200, resp.get_data(as_text=True)
    return cast("dict[str, object]", cast("dict[str, object]", resp.get_json())["result"])


def _is_archived(turn_id: int) -> bool:
    thread = Thread.of(_CHANNEL, turn_id)
    assert thread is not None, f"turn {turn_id} has no thread"
    return bool(thread.archived)


# ── archive and restore ──────────────────────────────────────────────────────


def test_archiving_moves_a_thread_from_the_list_to_the_archived_list(authed_client: AuthedClient) -> None:
    """The archived thread leaves the list and its total, and is the only one
    under Archived; the thread beside it is untouched."""
    client, _db, _store = authed_client
    _exchange(8501, "What's on my calendar today?", "You have no events today.")
    _exchange(8502, "Remind me to call the plumber.", "Noted.")
    assert _feed(client) == ([8502, 8501], 2)  # sanity: both listed before the archive
    assert _feed(client, "1") == ([], 0)

    assert _archive(client, 8501, True) == {"turn_id": 8501, "archived": True}

    assert _feed(client) == ([8502], 1)
    assert _feed(client, "1") == ([8501], 1)
    assert _feed(client, None) == ([8502, 8501], 2)  # unfiltered, the list holds both


def test_restoring_puts_an_archived_thread_back_in_the_list(authed_client: AuthedClient) -> None:
    client, _db, _store = authed_client
    _exchange(8511, "Book a table for two.", "Booked for 8pm.")
    _archive(client, 8511, True)
    assert _feed(client) == ([], 0)  # sanity: it really left the list

    assert _archive(client, 8511, False) == {"turn_id": 8511, "archived": False}

    assert _feed(client) == ([8511], 1)
    assert _feed(client, "1") == ([], 0)


def test_search_finds_archived_threads_unless_asked_for_one_list(db: sqlite3.Connection) -> None:
    """A plain search finds a match wherever it is filed; a search over the
    list finds only threads still in it, and one over Archived only archived
    ones — the two filters combine."""
    assert db is not None  # fixture is taken for its binding side effect (real DB gateway)
    _exchange(8521, "Draft the invoice for March.", "Drafted.")
    _exchange(8522, "Send the invoice for April.", "Sent.")
    _exchange(8523, "What's the weather?", "Sunny, 22C.")
    assert Thread.set_archived(_CHANNEL, 8521, True)

    found = [t.get("turn_id") for t in Transcript.recent_threads(_CHANNEL, query="invoice")]
    listed = [t.get("turn_id") for t in Transcript.recent_threads(_CHANNEL, query="invoice", archived=False)]
    archived = [t.get("turn_id") for t in Transcript.recent_threads(_CHANNEL, query="invoice", archived=True)]

    assert found == [8522, 8521]
    assert Transcript.count_turns(_CHANNEL, query="invoice") == 2
    assert listed == [8522]
    assert Transcript.count_turns(_CHANNEL, query="invoice", archived=False) == 1
    assert archived == [8521]
    assert Transcript.count_turns(_CHANNEL, query="invoice", archived=True) == 1


# ── nothing enters an archived thread ────────────────────────────────────────


def test_a_message_into_an_archived_thread_is_refused(db: sqlite3.Connection) -> None:
    """An archived thread is dead: the user's next message into it is refused,
    nothing is written to it, and it stays archived."""
    assert db is not None  # fixture is taken for its binding side effect (real DB gateway)
    _exchange(8531, "Plan my trip to Lisbon.", "Here is a plan.")
    assert Thread.set_archived(_CHANNEL, 8531, True)
    assert [t.get("turn_id") for t in Transcript.recent_threads(_CHANNEL, archived=False)] == []  # sanity
    rows = Transcript.filter("channel", _CHANNEL).filter("turn_id", 8531).count()

    with pytest.raises(ThreadArchived):
        MessageProcessor.deliver(UserConfig(), "hi", role="user", thread_id=8531)

    assert Transcript.filter("channel", _CHANNEL).filter("turn_id", 8531).count() == rows
    assert _is_archived(8531)
    assert Transcript.count_turns(_CHANNEL, archived=True) == 1
    assert Transcript.count_turns(_CHANNEL, archived=False) == 0


def test_a_working_thread_stays_archived_while_its_turn_keeps_writing(db: sqlite3.Connection) -> None:
    """Archiving hides a thread without stopping it: the rows its running turn
    goes on writing are not new activity, so it stays out of the list."""
    assert db is not None  # fixture is taken for its binding side effect (real DB gateway)
    working = MessageProcessor(UserConfig(), 8545, "Compare three laptops for me.")  # inert (I2)
    working.transcript_service.append_input(working.raw_input)
    assert Thread.set_archived(_CHANNEL, 8545, True)

    working.transcript_service.append_assistant("Looking up the first one.", settled=False)
    working.transcript_service.append_input("Keep going with the plan.", joined=True)

    assert _is_archived(8545)
    assert [t.get("turn_id") for t in Transcript.recent_threads(_CHANNEL, archived=True)] == [8545]


def test_a_label_landing_on_an_archived_thread_leaves_it_archived(db: sqlite3.Connection) -> None:
    """The thread's title is written after its first answer, which can be after
    the user already archived it. A title is not activity."""
    assert db is not None  # fixture is taken for its binding side effect (real DB gateway)
    _exchange(8551, "Summarise this article.", "Here is the summary.")
    assert Thread.set_archived(_CHANNEL, 8551, True)

    assert Thread.set_summary(_CHANNEL, 8551, "Article summary")

    assert _is_archived(8551)
    assert [t.get("turn_id") for t in Transcript.recent_threads(_CHANNEL, archived=True)] == [8551]


# ── refusals ─────────────────────────────────────────────────────────────────


def test_archiving_a_thread_that_does_not_exist_is_a_404(authed_client: AuthedClient) -> None:
    client, _db, _store = authed_client
    _exchange(8561, "Hello.", "Hi.")

    missing = client.post("/api/threads/archive/9999", json={"archived": True})
    sentinel = client.post("/api/threads/archive", json={"archived": True})

    assert missing.status_code == 404, missing.get_data(as_text=True)
    assert sentinel.status_code == 404, sentinel.get_data(as_text=True)
    assert not _is_archived(8561)  # nothing else was touched


def test_an_archive_change_without_a_flag_is_refused(authed_client: AuthedClient) -> None:
    client, _db, _store = authed_client
    _exchange(8571, "Hello.", "Hi.")

    resp = client.post("/api/threads/archive/8571", json={})

    assert resp.status_code == 422, resp.get_data(as_text=True)
    assert not _is_archived(8571)


def test_a_list_filter_other_than_0_or_1_is_refused(authed_client: AuthedClient) -> None:
    client, _db, _store = authed_client

    resp = client.get("/api/threads/all", query_string={"type": "user", "archived": "yes"})

    assert resp.status_code == 400, resp.get_data(as_text=True)


def test_a_thread_whose_turn_is_working_cannot_be_archived(authed_client: AuthedClient) -> None:
    """Archiving a working thread is refused: its turn is still writing, so the
    thread stays where it is — in the list, unarchived."""
    client, _db, _store = authed_client
    working = MessageProcessor(UserConfig(), 8591, "Compare three laptops for me.")  # inert (I2)
    working.uid = working.transcript_service.append_input(working.raw_input)
    working.current_transcript_id = working.uid
    assert working.turn_execution_service.open() is not None  # sanity: a real, open execution row

    resp = client.post("/api/threads/archive/8591", json={"archived": True})

    assert resp.status_code == 409, resp.get_data(as_text=True)
    assert "This thread is still working" in resp.get_data(as_text=True)
    assert not _is_archived(8591)
    assert _feed(client, "1") == ([], 0)


def test_a_thread_with_a_working_subagent_cannot_be_archived_until_it_ends(
    authed_client: AuthedClient,
) -> None:
    """A subagent the thread spawned still works after the thread's own turn
    ended, so the thread cannot be archived yet. Once that agent ends done the
    same request archives it."""
    client, _db, _store = authed_client
    _exchange(8601, "Search the web for bridge news.", "Searching for it.")
    with Database.transaction():
        agent = Agent(
            type=WebSearchAbility.NAME, prompt="find the bridge news", spawned_by_channel=_CHANNEL,
            spawned_in_turn=8601, turn_id=1, context_id=None,
        ).insert()
    assert awaits_reply(_CHANNEL, 8601)  # sanity: the running subagent still owes the thread an answer

    refused = client.post("/api/threads/archive/8601", json={"archived": True})

    assert refused.status_code == 409, refused.get_data(as_text=True)
    assert "A subagent in this thread is still working" in refused.get_data(as_text=True)
    assert not _is_archived(8601)

    assert Agent.end(agent.agent_id, agent.turn_id, Agent.DONE, None)

    assert _archive(client, 8601, True) == {"turn_id": 8601, "archived": True}
    assert _is_archived(8601)
    assert _feed(client, "1") == ([8601], 1)


def test_a_thread_whose_subagent_waits_on_its_reply_cannot_be_archived(
    authed_client: AuthedClient,
) -> None:
    """The subagent the thread spawned has stopped to ask its caller something,
    so its answer is still to come and the thread cannot be archived yet. Once
    that agent ends done on the turn its answer comes back on, the same request
    archives it."""
    client, _db, _store = authed_client
    _exchange(8611, "Search the web for ferry news.", "Searching for it.")
    with Database.transaction():
        agent = Agent(
            type=WebSearchAbility.NAME, prompt="find the ferry news", spawned_by_channel=_CHANNEL,
            spawned_in_turn=8611, turn_id=1, context_id=None,
        ).insert()
    # How a turn that stopped on a message to its caller ends its agent: waiting,
    # keeping the row it ended on — an agent whose ending row is gone is already
    # archived and owes nothing back.
    assert Agent.end(agent.agent_id, agent.turn_id, Agent.WAITING, Transcript.last_id(_CHANNEL, 8611))
    assert awaits_reply(_CHANNEL, 8611)  # sanity: a waiting subagent still owes the thread an answer

    refused = client.post("/api/threads/archive/8611", json={"archived": True})

    assert refused.status_code == 409, refused.get_data(as_text=True)
    assert "A subagent in this thread is still working" in refused.get_data(as_text=True)
    assert not _is_archived(8611)
    assert _feed(client, "1") == ([], 0)

    # The caller's reply takes the waiting agent onto its next turn, and that
    # turn ends it done: nothing is left to answer for.
    answer_turn = agent.turn_id + 1
    assert Agent.resume(agent.agent_id, answer_turn)
    assert Agent.end(agent.agent_id, answer_turn, Agent.DONE, None)

    assert _archive(client, 8611, True) == {"turn_id": 8611, "archived": True}
    assert _is_archived(8611)
    assert _feed(client, "1") == ([8611], 1)


# ── the migration ────────────────────────────────────────────────────────────


def _ledger_outcome(db: sqlite3.Connection) -> object:
    row = db.execute("SELECT outcome FROM schema_migrations WHERE key = 'threads-archived-column-v1'").fetchone()
    return None if row is None else row[0]


def test_a_fresh_install_records_the_archived_migration_as_not_needed(db: sqlite3.Connection) -> None:
    assert not needed(db)

    run_all(str(FileMapperService.get_db_path()))

    assert _ledger_outcome(db) == "noop"


def test_an_install_from_before_archiving_gains_the_column_with_every_thread_listed(
    db: sqlite3.Connection,
) -> None:
    """A database whose ``threads`` table predates archiving gets the column,
    and every thread it already had stays in the list."""
    _exchange(8581, "Hello.", "Hi.")
    db.execute("ALTER TABLE threads DROP COLUMN archived")
    db.commit()
    assert needed(db)  # sanity: the legacy shape really is missing the column

    run_all(str(FileMapperService.get_db_path()))

    assert _ledger_outcome(db) == "applied"
    assert not needed(db)
    assert db.execute("SELECT archived FROM threads WHERE turn_id = 8581").fetchone()[0] == 0
    assert [t.get("turn_id") for t in Transcript.recent_threads(_CHANNEL)] == [8581]
