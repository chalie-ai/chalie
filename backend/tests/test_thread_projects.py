# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""Feature tests: the person files a thread under a project, and an archived
thread takes no label of any kind.

A project is the person's own label — ``POST /api/projects/-1`` creates one
(name + preset colour), ``GET /api/projects/all`` lists them in the
case-insensitive order the unique name is unique in. ``POST
/api/threads/project/<turn_id>`` files a thread under one of them, and
``{"project_id": null}`` files it under none — Uncategorised, where a thread
starts. A name that is blank, past the character ceiling, or in a colour the
presets do not offer is refused (422) with the endpoint's own copy; a name two
creates both claim is a 409, in any case, since the unique index rides the
column's NOCASE collation. An id naming no project is refused (422) rather than
quietly uncategorising the thread, and a thread that does not exist is a 404.

An archived thread is read-only, so it takes neither a project nor a rename:
both are refused (409) exactly as a message into it is.

A thread also carries the transcript row it was read up to. A Chalie
(``assistant``) row newer than that marker lists the thread ``unread`` on the
feed, and ``POST /api/threads/read/<turn_id>`` moves the marker to the newest row
the thread holds and acks ``unread: false``; marking read is not writing into the
thread, so an archived thread takes it too. A thread carried forward with no
marker at all is never unread. The listing narrows a page to one group through
``project`` — one project's id, or ``none`` for the Uncategorised threads — and
that combines with ``archived``; any other value is a 400. Both the listing row
and one thread's block carry the ``project_id`` it is filed under.

Drives the real Flask app (``authed_client``), real ``TranscriptService`` writes
through inertly-constructed ``MessageProcessor`` instances, and the real
migration-built ``projects``/``threads`` tables. No mocks.
"""

import sqlite3
from typing import cast

import pytest
from flask.testing import FlaskClient

from configs.channels.user import UserConfig
from controllers.message_processor import MessageProcessor
from models.thread import Thread
from models.transcript import Transcript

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


def _create(client: FlaskClient, name: str, colour: str) -> tuple[int, dict[str, object]]:
    """``POST /api/projects/-1``; returns ``(status, whole envelope)`` so the
    refusals can read the copy the endpoint answered with."""
    resp = client.post("/api/projects/-1", json={"name": name, "colour": colour})
    return resp.status_code, cast("dict[str, object]", resp.get_json())


def _project(client: FlaskClient, name: str, colour: str = "blue") -> int:
    """A project created for the test, as its id."""
    status, body = _create(client, name, colour)
    assert status == 201, body
    return cast("int", cast("dict[str, object]", body["result"])["id"])


def _listing(client: FlaskClient) -> list[str]:
    """The project names through the real listing, in the order it returns them."""
    resp = client.get("/api/projects/all")
    assert resp.status_code == 200, resp.get_data(as_text=True)
    return [cast("str", p["name"]) for p in cast("list[dict[str, object]]", resp.get_json()["result"])]


def _file(client: FlaskClient, turn_id: int, project_id: int | None, *, type_: str | None = "user") -> dict[str, object]:
    """``POST /api/threads/project/<turn_id>``; asserts the 200 and returns its result."""
    args = {} if type_ is None else {"type": type_}
    resp = client.post(f"/api/threads/project/{turn_id}", json={"project_id": project_id}, query_string=args)
    assert resp.status_code == 200, resp.get_data(as_text=True)
    return cast("dict[str, object]", cast("dict[str, object]", resp.get_json())["result"])


def _filed_under(turn_id: int) -> int | None:
    """What the threads row really holds, read back through the row-model."""
    thread = Thread.of(_CHANNEL, turn_id)
    assert thread is not None, f"turn {turn_id} has no thread"
    return thread.project_id


def _archive(client: FlaskClient, turn_id: int) -> None:
    resp = client.post(f"/api/threads/archive/{turn_id}", json={"archived": True})
    assert resp.status_code == 200, resp.get_data(as_text=True)


def _feed(client: FlaskClient, **args: str) -> tuple[list[dict[str, object]], int]:
    """``GET /api/threads/all?type=user`` as ``(rows, total)`` — the endpoint's
    own rows, so a test reads the unread flag and the project off the DTO."""
    resp = client.get("/api/threads/all", query_string={"type": "user", **args})
    assert resp.status_code == 200, resp.get_data(as_text=True)
    body = cast("dict[str, object]", resp.get_json())
    rows = cast("list[dict[str, object]]", body["result"])
    return rows, cast("dict[str, int]", body["pagination"])["total"]


def _listed(client: FlaskClient, **args: str) -> tuple[list[int], int]:
    """The same listing as ``(turn ids, total)``: exactly which threads a filter
    leaves, and the pagination total it claims for them."""
    rows, total = _feed(client, **args)
    return [cast("int", r["turn_id"]) for r in rows], total


def _row(client: FlaskClient, turn_id: int, **args: str) -> dict[str, object]:
    """One thread's collapsed row out of the listing."""
    rows, _total = _feed(client, **args)
    matches = [r for r in rows if r["turn_id"] == turn_id]
    assert len(matches) == 1, f"turn {turn_id} listed {len(matches)} times in {rows}"
    return matches[0]


def _block(client: FlaskClient, turn_id: int) -> dict[str, object]:
    """``GET /api/threads/<turn_id>?type=user`` — one thread's full block."""
    resp = client.get(f"/api/threads/{turn_id}", query_string={"type": "user"})
    assert resp.status_code == 200, resp.get_data(as_text=True)
    return cast("dict[str, object]", cast("dict[str, object]", resp.get_json())["result"])


def _read(client: FlaskClient, turn_id: int) -> tuple[int, dict[str, object]]:
    """``POST /api/threads/read/<turn_id>?type=user``; returns ``(status, whole
    envelope)`` so a refusal can read the copy the endpoint answered with."""
    resp = client.post(f"/api/threads/read/{turn_id}", query_string={"type": "user"})
    return resp.status_code, cast("dict[str, object]", resp.get_json())


def _reply(mp: MessageProcessor, answer: str) -> int:
    """One further Chalie row into ``mp``'s thread, through the same production
    write an exchange lands through; returns the row id it wrote."""
    return mp.transcript_service.append_assistant(answer, settled=True)


def _read_row_id(turn_id: int) -> int | None:
    """What the threads row really holds as the read marker, through the
    row-model rather than the body."""
    thread = Thread.of(_CHANNEL, turn_id)
    assert thread is not None, f"turn {turn_id} has no thread"
    return thread.read_row_id


def _newest_row_id(turn_id: int) -> int:
    """The id of the turn's newest transcript row, read through the model."""
    rows = Transcript.by_turn(_CHANNEL, turn_id)
    assert rows, f"turn {turn_id} has no rows"
    return max(cast("int", r["id"]) for r in rows)


# ── creating a project ───────────────────────────────────────────────────────


def test_a_project_is_created_and_comes_back_in_the_listing(authed_client: AuthedClient) -> None:
    """A name and a preset colour make a label, and the listing reads it back
    with the id the thread action later files under."""
    client, _db, _store = authed_client

    status, body = _create(client, "Work", "blue")

    assert status == 201, body
    assert body["result"] == {"id": 1, "name": "Work", "colour": "blue"}
    assert _listing(client) == ["Work"]


def test_a_name_already_taken_in_any_case_is_a_409(authed_client: AuthedClient) -> None:
    """The person cannot hold "Work" and "work" as two labels: the unique index
    rides the column's NOCASE collation, so the second create is refused and the
    listing still holds one."""
    client, _db, _store = authed_client
    assert _create(client, "Work", "blue")[0] == 201  # sanity: the first create lands

    status, body = _create(client, "work", "amber")

    assert status == 409, body
    assert body["error"] == "A project with that name already exists."
    assert _listing(client) == ["Work"]


def test_a_blank_or_over_long_name_is_refused(authed_client: AuthedClient) -> None:
    """A label is a label: nothing to name with, or one past the 40-character
    ceiling, is refused with its own copy rather than being cut for the person."""
    client, _db, _store = authed_client

    blank = _create(client, "   ", "blue")
    too_long = _create(client, "n" * 41, "blue")

    assert blank[0] == 422, blank[1]
    assert blank[1]["error"] == "Give the project a name."
    assert too_long[0] == 422, too_long[1]
    assert too_long[1]["error"] == "That name is too long. Try a shorter one."
    assert _listing(client) == []


def test_a_colour_outside_the_presets_is_refused(authed_client: AuthedClient) -> None:
    """``colour`` is a key into a fixed set, never a free-form value: ``pink`` is
    not one of them, so the create is refused."""
    client, _db, _store = authed_client

    status, body = _create(client, "Work", "pink")

    assert status == 422, body
    assert body["error"] == "Pick one of the preset colours."
    assert _listing(client) == []


def test_the_listing_orders_names_case_insensitively(authed_client: AuthedClient) -> None:
    """The listing reads in the order the names are unique in — the NOCASE
    collation the UNIQUE index collides on — so a capitalised name does not sort
    apart from its lower-case neighbours."""
    client, _db, _store = authed_client
    for name in ("zebra", "Apple", "mango", "Banana"):
        assert _project(client, name) > 0

    assert _listing(client) == ["Apple", "Banana", "mango", "zebra"]


# ── filing a thread under a project ──────────────────────────────────────────


def test_filing_a_thread_stores_the_project_on_its_row(authed_client: AuthedClient) -> None:
    """The action answers with the thread and its new project, and the threads
    row really carries the id — read back through the row-model, not the body."""
    client, _db, _store = authed_client
    _exchange(8801, "Draft the Q3 board deck.", "Here is a first draft.")
    work = _project(client, "Work")
    assert _filed_under(8801) is None  # sanity: a fresh thread is uncategorised

    assert _file(client, 8801, work) == {"turn_id": 8801, "project_id": work}

    assert _filed_under(8801) == work


def test_filing_is_addressed_by_type_like_every_thread_route(authed_client: AuthedClient) -> None:
    """``?type=user`` resolves to the same channel the thread was written on, so
    the filing lands; an unknown type never reaches the row."""
    client, _db, _store = authed_client
    _exchange(8811, "Summarise the support inbox.", "Three urgent, five waiting.")
    work = _project(client, "Work")

    assert _file(client, 8811, work, type_="user") == {"turn_id": 8811, "project_id": work}
    assert _filed_under(8811) == work

    bad_type = client.post("/api/threads/project/8811", json={"project_id": work}, query_string={"type": "nope"})
    assert bad_type.status_code == 400, bad_type.get_data(as_text=True)
    assert _filed_under(8811) == work  # the refused call changed nothing


def test_filing_under_none_puts_the_thread_back_to_uncategorised(authed_client: AuthedClient) -> None:
    """``null`` is not a missing project but the person taking the label off: the
    row holds no id again."""
    client, _db, _store = authed_client
    _exchange(8821, "Book the dentist for next week.", "Booked for Tuesday.")
    work = _project(client, "Work")
    _file(client, 8821, work)
    assert _filed_under(8821) == work  # sanity: it was filed

    assert _file(client, 8821, None) == {"turn_id": 8821, "project_id": None}

    assert _filed_under(8821) is None


def test_filing_moves_a_thread_from_one_project_to_another(authed_client: AuthedClient) -> None:
    """A thread is filed, never copied: the last label written is the one it
    carries."""
    client, _db, _store = authed_client
    _exchange(8831, "Plan the offsite agenda.", "Here are three shapes.")
    work = _project(client, "Work")
    home = _project(client, "Home", "green")
    _file(client, 8831, work)

    _file(client, 8831, home)

    assert _filed_under(8831) == home


# ── refusals ─────────────────────────────────────────────────────────────────


def test_filing_under_a_project_that_does_not_exist_is_refused(authed_client: AuthedClient) -> None:
    """The project the person picked was deleted between their list and their
    click: refused, not quietly uncategorised, and the row is left alone."""
    client, _db, _store = authed_client
    _exchange(8841, "Tidy the downloads folder.", "Done — 2GB freed.")
    work = _project(client, "Work")
    _file(client, 8841, work)

    resp = client.post("/api/threads/project/8841", json={"project_id": 9999})

    assert resp.status_code == 422, resp.get_data(as_text=True)
    assert resp.get_json()["error"] == "That project doesn't exist."
    assert _filed_under(8841) == work  # still where it was


def test_filing_a_thread_that_does_not_exist_is_a_404(authed_client: AuthedClient) -> None:
    """A thread the user never had is a 404, whether addressed by a missing turn
    id or by the create sentinel; the project is untouched either way."""
    client, _db, _store = authed_client
    _exchange(8851, "Hello.", "Hi.")
    work = _project(client, "Work")
    assert _filed_under(8851) is None  # sanity

    missing = client.post("/api/threads/project/9999", json={"project_id": work})
    sentinel = client.post("/api/threads/project", json={"project_id": work})

    assert missing.status_code == 404, missing.get_data(as_text=True)
    assert sentinel.status_code == 404, sentinel.get_data(as_text=True)
    assert Thread.of(_CHANNEL, 9999) is None  # the miss created no thread
    assert _filed_under(8851) is None  # nothing else was touched


def test_an_archived_thread_takes_neither_a_project_nor_a_name(authed_client: AuthedClient) -> None:
    """Archiving closes the thread: neither filing it under a project nor
    renaming it lands, both are refused with the archive copy, and the thread
    keeps what it had before it was archived."""
    client, _db, _store = authed_client
    _exchange(8861, "Compare the two quotes.", "The second is cheaper.")
    work = _project(client, "Work")
    assert client.post("/api/threads/rename/8861", json={"name": "Quote comparison"}).status_code == 200
    _archive(client, 8861)

    project_refused = client.post("/api/threads/project/8861", json={"project_id": work})
    rename_refused = client.post("/api/threads/rename/8861", json={"name": "Renamed while archived"})

    assert project_refused.status_code == 409, project_refused.get_data(as_text=True)
    assert "This thread is archived. Restore it to continue." in project_refused.get_data(as_text=True)
    assert rename_refused.status_code == 409, rename_refused.get_data(as_text=True)
    assert "This thread is archived. Restore it to continue." in rename_refused.get_data(as_text=True)
    assert _filed_under(8861) is None  # nothing landed
    renamed = Thread.of(_CHANNEL, 8861)
    assert renamed is not None and renamed.summary == "Quote comparison"

    client.post("/api/threads/archive/8861", json={"archived": False})

    assert _file(client, 8861, work) == {"turn_id": 8861, "project_id": work}
    assert _filed_under(8861) == work  # restored, it takes the label


# ── what the feed reports as unread ──────────────────────────────────────────


def test_a_thread_with_a_chalie_reply_lists_as_unread(authed_client: AuthedClient) -> None:
    """A fresh thread is read up to nothing, so the answer waiting in it is
    unread: the listing row says so, in the body the feed renders from."""
    client, _db, _store = authed_client
    _exchange(8871, "What did I miss while I was out?", "Two messages and one decision.")

    assert _read_row_id(8871) == 0  # a new thread starts read up to nothing
    assert _row(client, 8871)["unread"] is True


def test_marking_a_thread_read_acks_read_and_clears_the_feed_flag(authed_client: AuthedClient) -> None:
    """``POST /api/threads/read/<turn_id>`` moves the marker to the newest row
    the thread holds — the ack and the listing agree it is read."""
    client, _db, _store = authed_client
    _exchange(8881, "Summarise the support inbox.", "Three urgent, five waiting.")
    assert _row(client, 8881)["unread"] is True  # sanity: it was unread

    status, body = _read(client, 8881)

    assert status == 200, body
    assert body["result"] == {"turn_id": 8881, "unread": False}
    assert _row(client, 8881)["unread"] is False
    assert _read_row_id(8881) == _newest_row_id(8881)  # up to the last row it holds


def test_a_chalie_reply_after_the_read_lists_the_thread_unread_again(authed_client: AuthedClient) -> None:
    """The marker sits on the row read, not on the thread: a Chalie row written
    after it is unread again, and the marker itself has not moved."""
    client, _db, _store = authed_client
    mp = _exchange(8891, "How did the sale go?", "Up twelve per cent.")
    _read(client, 8891)
    assert _row(client, 8891)["unread"] is False  # sanity: read once
    read_up_to = _read_row_id(8891)
    assert read_up_to is not None  # sanity: the read left a marker

    answer_row = _reply(mp, "Q4 landed above plan as well.")

    assert _row(client, 8891)["unread"] is True
    assert _read_row_id(8891) == read_up_to  # the marker itself did not move
    assert read_up_to < answer_row  # ... and the new row sits past it


def test_a_thread_holding_only_the_persons_own_message_lists_as_read(authed_client: AuthedClient) -> None:
    """Nothing of Chalie's has been written, so there is nothing unread — even
    though the thread is read up to row 0."""
    client, _db, _store = authed_client
    mp = MessageProcessor(UserConfig(), 8901, "Where should we eat tomorrow?")  # inert (I2)
    mp.uid = mp.transcript_service.append_input(mp.raw_input)
    mp.current_transcript_id = mp.uid

    row = _row(client, 8901)
    assert row["row_count"] == 1  # the person's message is the only row
    assert row["unread"] is False
    assert _read_row_id(8901) == 0


def test_a_thread_carried_forward_with_no_read_marker_is_never_unread(authed_client: AuthedClient) -> None:
    """A thread written before the read marker existed carries none. Its Chalie
    rows have nothing to be newer than, so it lists read rather than lighting up
    every old thread in the feed at once."""
    client, _db, _store = authed_client
    _exchange(8911, "Anything new from the school?", "One permission slip to sign.")
    assert _row(client, 8911)["unread"] is True  # sanity: a marker of 0 makes it unread

    # The row a pre-feature thread was carried forward with: no marker at all.
    Thread._bound_connection().execute(  # noqa: SLF001
        "UPDATE threads SET read_row_id = NULL WHERE channel = ? AND turn_id = ?",
        (_CHANNEL, 8911),
    )

    assert _read_row_id(8911) is None
    assert _row(client, 8911)["unread"] is False


# ── marking a thread read ────────────────────────────────────────────────────


def test_marking_a_thread_that_does_not_exist_is_a_404(authed_client: AuthedClient) -> None:
    """A thread the person never had has nothing to mark; the miss creates no
    thread and leaves the thread beside it untouched."""
    client, _db, _store = authed_client
    _exchange(8921, "Track the flights to Lisbon.", "Two under 400 euro return.")
    assert _read_row_id(8921) == 0  # sanity

    status, body = _read(client, 9999)

    assert status == 404, body
    assert body["error"] == "Thread not found"
    assert Thread.of(_CHANNEL, 9999) is None  # the miss created no thread
    assert _read_row_id(8921) == 0  # nothing else moved


def test_an_archived_thread_still_takes_the_read(authed_client: AuthedClient) -> None:
    """Opening an archived thread to read it stays allowed: marking read is not
    writing into it, so the marker moves and the Archived list shows it read."""
    client, _db, _store = authed_client
    mp = _exchange(8931, "Compare the two quotes.", "The second is cheaper.")
    _read(client, 8931)
    _reply(mp, "Its warranty is longer too.")
    _archive(client, 8931)
    assert _row(client, 8931, archived="1")["unread"] is True  # unread, under Archived

    status, body = _read(client, 8931)

    assert status == 200, body
    assert body["result"] == {"turn_id": 8931, "unread": False}
    assert _read_row_id(8931) == _newest_row_id(8931)
    assert _row(client, 8931, archived="1")["unread"] is False


# ── the project filter on the feed ───────────────────────────────────────────


def test_the_project_filter_pages_only_the_threads_filed_under_it(authed_client: AuthedClient) -> None:
    """``project=<id>`` narrows the page to one group and its total narrows with
    it; leaving the filter out still lists every group."""
    client, _db, _store = authed_client
    work = _project(client, "Work")
    home = _project(client, "Home", "green")
    _exchange(8941, "Draft the board deck.", "Here is a first draft.")
    _exchange(8942, "Book the plumber.", "Booked for Thursday.")
    _exchange(8943, "Pick a birthday cake.", "The chocolate one.")
    _file(client, 8941, work)
    _file(client, 8942, home)

    assert _listed(client, project=str(work)) == ([8941], 1)
    assert _listed(client, project=str(home)) == ([8942], 1)
    assert _listed(client, project="none") == ([8943], 1)
    assert _listed(client) == ([8943, 8942, 8941], 3)


def test_the_none_project_filter_follows_where_each_thread_is_filed(authed_client: AuthedClient) -> None:
    """``none`` is the group no project files, worked out off the row each time:
    filing a thread takes it out of it, unfiling puts it back."""
    client, _db, _store = authed_client
    work = _project(client, "Work")
    _exchange(8951, "Tidy the downloads folder.", "Done — 2GB freed.")
    _exchange(8952, "Renew the passport.", "Started the online form.")
    _file(client, 8951, work)
    assert _listed(client, project="none") == ([8952], 1)  # sanity

    _file(client, 8952, work)

    assert _listed(client, project="none") == ([], 0)
    assert _listed(client, project=str(work)) == ([8952, 8951], 2)

    _file(client, 8951, None)

    assert _listed(client, project="none") == ([8951], 1)
    assert _listed(client, project=str(work)) == ([8952], 1)


def test_the_project_and_archived_filters_narrow_the_same_page(authed_client: AuthedClient) -> None:
    """The two filters stack: an archived thread is in its project only under
    ``archived=1``, and the active page of that project is empty."""
    client, _db, _store = authed_client
    work = _project(client, "Work")
    _exchange(8961, "Plan the offsite agenda.", "Here are three shapes.")
    _exchange(8962, "Write the sprint retro.", "Three keeps, two changes.")
    _file(client, 8961, work)

    _archive(client, 8961)

    assert _listed(client, project=str(work), archived="0") == ([], 0)
    assert _listed(client, project=str(work), archived="1") == ([8961], 1)
    assert _listed(client, project="none", archived="0") == ([8962], 1)
    assert _listed(client, project="none", archived="1") == ([], 0)


def test_a_project_filter_that_is_neither_none_nor_an_id_is_a_400(authed_client: AuthedClient) -> None:
    """``project`` is a group, not free text: ``abc`` is refused with its own
    copy, and the page beside it is untouched."""
    client, _db, _store = authed_client
    _exchange(8971, "Summarise the news today.", "Four stories worth your time.")

    resp = client.get("/api/threads/all", query_string={"type": "user", "project": "abc"})

    assert resp.status_code == 400, resp.get_data(as_text=True)
    assert resp.get_json()["error"] == "project must be none or a project id"
    assert _listed(client, project="none") == ([8971], 1)


def test_the_listing_and_the_thread_block_both_carry_the_filed_project(authed_client: AuthedClient) -> None:
    """The person lands on a thread from the listing and opens it: both reads
    say which project it sits under, and no project at all before it is filed."""
    client, _db, _store = authed_client
    _exchange(8981, "Summarise the vendor contract.", "Two clauses need a lawyer.")
    assert _row(client, 8981)["project_id"] is None
    assert _block(client, 8981)["project_id"] is None
    work = _project(client, "Work")

    _file(client, 8981, work)

    assert _row(client, 8981)["project_id"] == work
    block = _block(client, 8981)
    assert block["project_id"] == work
    assert block["turn_id"] == 8981


def test_the_thread_block_carries_unread_through_a_read_and_a_later_reply(authed_client: AuthedClient) -> None:
    """The feed row re-renders from the thread block every time a reply lands,
    so the block says unread exactly when the listing does: before the read,
    not after it, and again once Chalie answers past the read."""
    client, _db, _store = authed_client
    mp = _exchange(8991, "Is the server patched?", "Patched and rebooted.")
    assert _block(client, 8991)["unread"] is True

    _read(client, 8991)
    assert _block(client, 8991)["unread"] is False

    _reply(mp, "The backup finished as well.")
    assert _block(client, 8991)["unread"] is True
    assert _row(client, 8991)["unread"] is True  # the listing agrees
