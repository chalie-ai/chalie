# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""Feature tests for the three memories-index tools — ``memory_write``,
``memory_read`` and ``memory_search``.

Each tool is driven the way the dispatcher drives it: its param bag
(``from_params`` — the shape gate, which never opens a connection) and then
``run()`` (the store question and the write), against the real migrated SQLite
file of the ``db`` fixture. Every assertion lands on both halves of a call: the
text the model reads back, and the rows in ``memories``, ``memory_keywords`` and
``memory_links`` that make that text true — a render that agrees with an
imagined store proves nothing. Zero mocks.

Every way a write can be refused — a ``line`` over its cap or carrying a break,
too many keywords, a malformed or dead ``[[id]]`` token, an unknown ``id`` to
rewrite — shares one assertion shape (params → code, message, nothing stored)
and so lives in ONE parametrised test rather than one per shape: the contract is
the same for all of them, and only which guard answers differs.
"""

import sqlite3
from datetime import datetime
from typing import TypeVar, cast
from zoneinfo import ZoneInfo

import pytest

from abilities._result import ToolResult
from abilities.memory_read import MemoryRead
from abilities.memory_search import MemorySearch
from abilities.memory_write import MemoryWrite
from contracts.params.memory_read_params_bag import MemoryReadParamsBag
from contracts.params.memory_search_params_bag import MemorySearchParamsBag
from contracts.params.memory_write_params_bag import MemoryWriteParamsBag
from contracts.params.param_bag import ParamBag
from services.telemetry_service import TelemetryService

pytestmark = pytest.mark.unit


_T = TypeVar("_T", bound=ParamBag)


def _bag(bag_cls: type[_T], params: dict[str, object]) -> _T:
    bag = bag_cls.from_params(params)
    assert not isinstance(bag, ToolResult)
    return cast("_T", bag)


def _text(result: ToolResult) -> str:
    """The prose body of a result — all three tools answer in plain text, so the
    render can be asserted whole instead of fished for fragments."""
    assert isinstance(result.body, str)
    return result.body


def _save(**params: object) -> int:
    """Run ``memory_write`` and hand back the id it reports: the id is the whole
    currency of this store, and reading it out of the tool's own answer is part
    of what these tests check."""
    saved = MemoryWrite().run(_bag(MemoryWriteParamsBag, params))
    assert saved.status == "success"
    rendered = _text(saved)
    assert rendered.startswith("Saved #")
    return int(rendered.split("#", 1)[1].split(" ", 1)[0])


def _write_params(**over: object) -> dict[str, object]:
    """A well-formed ``memory_write`` payload with ``over`` applied, so each
    refusal case states only the one parameter it breaks."""
    params: dict[str, object] = {
        "line": "He takes his coffee black, no sugar",
        "body": "Asked twice at the cafe and confirmed it himself",
        "keywords": ["coffee", "drink"],
    }
    params.update(over)
    return params


def _keywords(db: sqlite3.Connection, memory_id: int) -> list[str]:
    """The keyword rows a memory carries — as stored, not as re-normalised."""
    return [
        str(row[0])
        for row in db.execute(
            "SELECT keyword FROM memory_keywords WHERE memory_id = ? ORDER BY keyword",
            (memory_id,),
        ).fetchall()
    ]


def _links(db: sqlite3.Connection) -> list[tuple[int, int]]:
    """Every ``(from_id, to_id)`` row in ``memory_links``."""
    return [
        (int(row[0]), int(row[1]))
        for row in db.execute(
            "SELECT from_id, to_id FROM memory_links ORDER BY from_id, to_id"
        ).fetchall()
    ]


def _day(db: sqlite3.Connection, memory_id: int) -> str:
    """The ``happened_on`` the row was actually stored with."""
    row = db.execute(
        "SELECT happened_on FROM memories WHERE id = ?", (memory_id,)
    ).fetchone()
    assert row is not None
    return str(row["happened_on"])


def _stored(db: sqlite3.Connection, table: str) -> int:
    """How many rows a table holds — the NOTHING-was-written half of a refusal."""
    row = db.execute(f"SELECT COUNT(*) FROM {table}").fetchone()
    assert row is not None
    return int(row[0])


def _assert_nothing_stored(db: sqlite3.Connection) -> None:
    """A refusal is a refusal only when all three tables are still empty."""
    assert _stored(db, "memories") == 0
    assert _stored(db, "memory_keywords") == 0
    assert _stored(db, "memory_links") == 0


# ── 1. The write → read round trip ──────────────────────────────────────────


def test_write_then_read_round_trip(db: sqlite3.Connection) -> None:
    """One call saves, the next reads it back: keywords reach the index
    normalised and deduplicated, an omitted date becomes today, and the read
    renders line, keywords and body.

    The keyword list here doubles as the accepted side of the ``MAX_KEYWORDS``
    bound: ten raw terms, two of them the same term dressed differently, land as
    eight rows — the cap counts DISTINCT keywords after normalising, and eight is
    inside it. The refusal of nine is in the merged refusal test below."""
    # No heartbeat yet, so the person's zone is locale_service's fallback (UTC)
    # and "today" is unambiguous here; the next test pins the PERSON's day.
    today = datetime.now(ZoneInfo("UTC")).date().isoformat()
    indexed = ["black", "cafe", "coffee beans", "drink", "habit", "morning",
               "preference", "ritual"]

    saved = MemoryWrite().run(
        _bag(
            MemoryWriteParamsBag,
            {
                "line": "He takes his coffee black, no sugar",
                "body": "Asked twice at the cafe and confirmed it himself",
                "keywords": [
                    "  Coffee  Beans",
                    "Drink",
                    "drink",
                    "preference",
                    " cafe",
                    "cafe ",
                    "habit",
                    "black",
                    "morning",
                    "ritual",
                ],
            },
        )
    )

    row = db.execute("SELECT id, happened_on, line, body FROM memories").fetchone()
    assert row is not None
    memory_id = int(row["id"])
    assert _text(saved) == f"Saved #{memory_id} ({today}) {row['line']}"
    assert row["line"] == "He takes his coffee black, no sugar"
    assert row["body"] == "Asked twice at the cafe and confirmed it himself"
    assert row["happened_on"] == today
    # '  Coffee  Beans' indexed as one normalised term, 'Drink'/'drink' and the two
    # spellings of 'cafe' each collapsed to a single row: the index is the only
    # searchable field, so it must be the same form the search side asks with.
    assert _keywords(db, memory_id) == indexed

    read = MemoryRead().run(_bag(MemoryReadParamsBag, {"id": memory_id}))
    assert _text(read) == (
        f"#{memory_id} ({today}) He takes his coffee black, no sugar\n"
        f"keywords: {', '.join(indexed)}\n"
        "\n"
        "Asked twice at the cafe and confirmed it himself"
    )


def test_an_omitted_date_defaults_to_today_in_the_persons_day(
    db: sqlite3.Connection,
) -> None:
    """The default is the person's today, not the server's. Two heartbeats whose
    zones sit 25 hours apart (Pacific/Kiritimati UTC+14, Pacific/Midway UTC-11)
    are ALWAYS on different calendar days, so a default read off the server clock
    would answer the same date twice and this fails loudly."""
    saved: list[int] = []
    for zone in ("Pacific/Kiritimati", "Pacific/Midway"):
        TelemetryService.write({"timezone": zone})
        saved.append(
            _save(
                line="He signs off past midnight and calls it the next day",
                body="the day he means is the day he is standing in",
                keywords=["routine"],
            )
        )

    assert [_day(db, memory_id) for memory_id in saved] == [
        datetime.now(ZoneInfo("Pacific/Kiritimati")).date().isoformat(),
        datetime.now(ZoneInfo("Pacific/Midway")).date().isoformat(),
    ]


# ── 2. [[id]] links, walked from both ends ──────────────────────────────────


def test_a_link_in_the_body_walks_both_ways(db: sqlite3.Connection) -> None:
    """B's body naming ``[[A]]`` is exactly one ``memory_links`` row, and each
    end names the other under its own heading."""
    coffee = _save(
        line="He takes his coffee black, no sugar",
        body="Asked twice at the cafe and confirmed it himself",
        keywords=["coffee"],
        date="2026-05-02",
    )
    cafe = _save(
        line="The cafe stopped serving espresso",
        body=f"because the machine died, see [[{coffee}]]",
        keywords=["cafe", "coffee"],
        date="2026-05-09",
    )

    assert _links(db) == [(cafe, coffee)]

    assert _text(MemoryRead().run(_bag(MemoryReadParamsBag, {"id": coffee}))) == (
        f"#{coffee} (2026-05-02) He takes his coffee black, no sugar\n"
        "keywords: coffee\n"
        "\n"
        "Asked twice at the cafe and confirmed it himself\n"
        "\n"
        "linked from:\n"
        f"#{cafe} (2026-05-09) The cafe stopped serving espresso"
    )
    # The other direction, and no empty "linked from:" heading on a memory that
    # nothing points at: a heading with nothing after it reads like a bug.
    assert _text(MemoryRead().run(_bag(MemoryReadParamsBag, {"id": cafe}))) == (
        f"#{cafe} (2026-05-09) The cafe stopped serving espresso\n"
        "keywords: cafe, coffee\n"
        "\n"
        f"because the machine died, see [[{coffee}]]\n"
        "\n"
        "links to:\n"
        f"#{coffee} (2026-05-02) He takes his coffee black, no sugar"
    )


# ── 3. Refusals — the bad parameter is named, nothing is written ─────────────


@pytest.mark.parametrize(
    ("params", "code", "why"),
    [
        # The line is what every pointer shows: one sentence, at most 120
        # characters. Length overflow and an embedded break are separate answers.
        (
            _write_params(line="x" * (MemoryWriteParamsBag.MAX_LINE_CHARS + 1)),
            "invalid-param",
            "'line' exceeds 120 characters (received 121).",
        ),
        (
            _write_params(line="He takes his coffee black,\nno sugar"),
            "invalid-param",
            "'line' must be one single line.",
        ),
        # A break is anything str.splitlines() breaks on, not just '\n' — the
        # carriage return of a Windows paste and the Unicode line separator a
        # browser sends are the two that reach this tool in the wild.
        (
            _write_params(line="He takes his coffee black,\rno sugar"),
            "invalid-param",
            "'line' must be one single line.",
        ),
        (
            _write_params(line="He takes his coffee black,\u2028no sugar"),
            "invalid-param",
            "'line' must be one single line.",
        ),
        # The cap counts DISTINCT keywords after normalising, and overflow is
        # refused rather than trimmed — a keyword dropped silently is a memory
        # that never surfaces. Eight being accepted is proven by the round trip.
        (
            _write_params(
                keywords=[
                    "one", "two", "three", "four", "five",
                    "six", "seven", "eight", "nine", "nine",
                ]
            ),
            "invalid-param",
            "'keywords' accepts at most 8 (received 9 distinct).",
        ),
        # ``[[abc]]`` is not an id: every bad token is named in one pass so the
        # body is fixed in one retry, not one per round.
        (
            _write_params(
                body="because the machine died, see [[abc]] and [[tomorrow]]"
            ),
            "invalid-param",
            "Body links must be '[[id]]' with digits only: [[abc]], [[tomorrow]].",
        ),
        # Shape is not truth: these ids pass the bag and the ABILITY asks the
        # store, so the model gets a named refusal instead of SQLite's
        # foreign-key error.
        (
            _write_params(body="because the machine died, see [[999]] and [[998]]"),
            "invalid-param",
            "Body links to memories that do not exist: [[999]], [[998]].",
        ),
        # Same for the id being rewritten: asked before the write, so the answer
        # is ``not-found`` naming the id rather than the ValueError that
        # :meth:`MemoryRow.write` raises to keep its children clean.
        (
            _write_params(id=4242),
            "not-found",
            "No memory with id 4242 to rewrite.",
        ),
    ],
)
def test_a_refusal_names_what_was_wrong_and_stores_nothing(
    db: sqlite3.Connection, params: dict[str, object], code: str, why: str
) -> None:
    """One bad parameter refuses the whole write: the answer names it (and every
    other offender of the same kind), and all three tables stay empty — a refusal
    that left a half-written memory behind would be the worst of both."""
    gate = MemoryWriteParamsBag.from_params(params)
    # Shape first: a line, keyword or token the bag cannot accept never reaches
    # the store, and only what the bag passes on is put to the ability, which is
    # where existence is asked.
    rejected = gate if isinstance(gate, ToolResult) else MemoryWrite().run(gate)

    assert rejected.status == "error"
    assert rejected.code == code
    assert _text(rejected) == why
    _assert_nothing_stored(db)


def test_a_memory_cannot_be_rewritten_to_link_to_itself(
    db: sqlite3.Connection,
) -> None:
    """A self-link is a cycle the walker would follow forever, so the rewrite is
    refused before the store sees it, and the memory stays exactly as it was."""
    coffee = _save(
        line="He takes his coffee black, no sugar",
        body="Asked twice at the cafe and confirmed it himself",
        keywords=["coffee", "drink"],
        date="2026-05-02",
    )

    rejected = MemoryWriteParamsBag.from_params(
        {
            "id": coffee,
            "line": "He takes his coffee black, no sugar",
            "body": f"correcting himself, see [[{coffee}]]",
            "keywords": ["coffee"],
        }
    )
    assert isinstance(rejected, ToolResult)
    assert rejected.code == "invalid-param"
    assert f"[[{coffee}]]" in _text(rejected)

    assert _links(db) == []
    assert _keywords(db, coffee) == ["coffee", "drink"]
    assert _stored(db, "memories") == 1


# ── 4. Rewrite in place by id ───────────────────────────────────────────────


def test_a_rewrite_keeps_the_id_and_replaces_keywords_and_links(
    db: sqlite3.Connection,
) -> None:
    """Passing ``id`` is the whole memory again, not a patch: the id and its
    ``created_at`` survive, the old keywords and links are gone, and
    ``updated_at`` is stamped."""
    old_note = _save(
        line="Measured the write contention first",
        body="ten seconds of locked writes",
        keywords=["database"],
        date="2026-03-06",
    )
    new_note = _save(
        line="The scheduler writes while the API reads",
        body="one writer, many readers",
        keywords=["wal"],
        date="2026-03-08",
    )
    decision = _save(
        line="Chose SQLite WAL so the worker and the API share one DB",
        body=f"the first reasoning, see [[{old_note}]]",
        keywords=["database", "sqlite"],
        date="2026-03-07",
    )
    assert _links(db) == [(decision, old_note)]
    assert _keywords(db, decision) == ["database", "sqlite"]

    before = db.execute(
        "SELECT created_at FROM memories WHERE id = ?", (decision,)
    ).fetchone()
    assert before is not None
    created_at = str(before["created_at"])
    # Pin updated_at in the past: the schema stamps it with datetime('now'), which
    # has one-second resolution, so a rewrite a heartbeat after the insert would
    # otherwise compare two identical strings.
    db.execute(
        "UPDATE memories SET updated_at = '2000-01-01 00:00:00' WHERE id = ?",
        (decision,),
    )
    db.commit()

    rewrote = MemoryWrite().run(
        _bag(
            MemoryWriteParamsBag,
            {
                "id": decision,
                "line": "Chose SQLite WAL so the worker and the API share one file",
                "body": f"because the scheduler writes, see [[{new_note}]]",
                "keywords": ["database", "wal", "decision"],
                "date": "2026-03-09",
            },
        )
    )
    assert _text(rewrote) == (
        f"Rewrote #{decision} (2026-03-09) "
        "Chose SQLite WAL so the worker and the API share one file"
    )

    after = db.execute(
        "SELECT happened_on, line, body, created_at, updated_at FROM memories "
        "WHERE id = ?",
        (decision,),
    ).fetchone()
    assert after is not None
    assert after["line"] == "Chose SQLite WAL so the worker and the API share one file"
    assert after["body"] == f"because the scheduler writes, see [[{new_note}]]"
    assert after["happened_on"] == "2026-03-09"
    assert str(after["created_at"]) == created_at
    assert str(after["updated_at"]) > "2000-01-01 00:00:00"

    # No new row, and the children replaced wholesale rather than appended to.
    assert _stored(db, "memories") == 3
    assert _keywords(db, decision) == ["database", "decision", "wal"]
    assert _links(db) == [(decision, new_note)]


def test_a_rewrite_that_omits_the_date_keeps_the_day_it_happened_on(
    db: sqlite3.Connection,
) -> None:
    """An omitted ``date`` means "the day this memory is about", not "today": a
    rewrite that leaves it out keeps the stored ``happened_on`` and echoes THAT
    day back, while line, body and keywords are replaced as always."""
    today = datetime.now(ZoneInfo("UTC")).date().isoformat()
    # Otherwise a default-to-today regression could pass by accident.
    assert today != "2026-01-15"

    note = _save(
        line="Shipped the memory index on a Sunday",
        body="the migration ran while nobody was watching",
        keywords=["release", "memory"],
        date="2026-01-15",
    )

    rewrote = MemoryWrite().run(
        _bag(
            MemoryWriteParamsBag,
            {
                "id": note,
                "line": "Shipped the memory index on a Sunday",
                "body": "it ran while nobody was watching; the verb was the bug",
                "keywords": ["release"],
            },
        )
    )

    assert _text(rewrote) == (
        f"Rewrote #{note} (2026-01-15) Shipped the memory index on a Sunday"
    )
    # The rewrite really happened, so the day survived it rather than nothing
    # having been written at all.
    assert _day(db, note) == "2026-01-15"
    assert _keywords(db, note) == ["release"]
    assert _stored(db, "memories") == 1


# ── 5. Search — ranking and the miss ────────────────────────────────────────


def test_search_ranks_keyword_overlap_first_then_newest_date(
    db: sqlite3.Connection,
) -> None:
    """A memory carrying two of the query's keywords beats one carrying one no
    matter its date; among equals the newest day comes first; and each hit line
    carries its own keywords, which is what aims the next query."""
    both = _save(
        line="Coffee on the ferry to Gozo",
        body="the cup was paper, the view was not",
        keywords=["coffee", "ferry", "trip"],
        date="2026-04-18",
    )
    newer = _save(
        line="Coffee at the cafe in Zabbar",
        body="black, as always",
        keywords=["cafe", "coffee"],
        date="2026-05-30",
    )
    older = _save(
        line="Coffee while the flight waited",
        body="gate 12, two hours late",
        keywords=["coffee"],
        date="2026-02-11",
    )

    # The index rows the ranking is computed from — a hit with no keyword row
    # behind it is a coincidence, not a match.
    assert _stored(db, "memories") == 3
    assert _keywords(db, both) == ["coffee", "ferry", "trip"]
    assert _keywords(db, newer) == ["cafe", "coffee"]
    assert _keywords(db, older) == ["coffee"]

    hits = MemorySearch().run(
        _bag(MemorySearchParamsBag, {"keywords": ["coffee", "trip"]})
    )
    assert _text(hits) == "\n".join(
        [
            f"#{both} (2026-04-18) Coffee on the ferry to Gozo "
            "— keywords: coffee, ferry, trip",
            f"#{newer} (2026-05-30) Coffee at the cafe in Zabbar "
            "— keywords: cafe, coffee",
            f"#{older} (2026-02-11) Coffee while the flight waited "
            "— keywords: coffee",
        ]
    )


def test_search_with_nothing_matching_names_the_keywords_it_tried(
    db: sqlite3.Connection,
) -> None:
    """A miss is a healthy store with nothing matching, not an empty success: the
    keywords come back so the model re-asks with different words."""
    _save(
        line="He takes his coffee black, no sugar",
        body="Asked twice at the cafe and confirmed it himself",
        keywords=["coffee", "drink"],
        date="2026-05-02",
    )
    # The store is not empty — one keyword row is indexed and it simply is not
    # the one asked for.
    assert _stored(db, "memory_keywords") == 2

    missed = MemorySearch().run(
        _bag(MemorySearchParamsBag, {"keywords": ["helicopter"]})
    )
    assert missed.status == "success"
    assert _text(missed) == "No memories match: helicopter."


# ── 6. The store's own guarantee about deletion ─────────────────────────────


def test_a_memory_another_one_links_to_cannot_be_deleted(
    db: sqlite3.Connection,
) -> None:
    """``memory_links.to_id`` carries no ON DELETE CASCADE on purpose: the link
    has to go before the memory it points at, so a walk can never be left
    pointing at nothing. Enforced by SQLite, not by a convention."""
    coffee = _save(
        line="He takes his coffee black, no sugar",
        body="Asked twice at the cafe and confirmed it himself",
        keywords=["coffee"],
        date="2026-05-02",
    )
    cafe = _save(
        line="The cafe stopped serving espresso",
        body=f"because the machine died, see [[{coffee}]]",
        keywords=["cafe"],
        date="2026-05-09",
    )
    assert _links(db) == [(cafe, coffee)]

    with pytest.raises(sqlite3.IntegrityError):
        db.execute("DELETE FROM memories WHERE id = ?", (coffee,))
    assert _stored(db, "memories") == 2

    # Drop the link and the same delete goes through — proving it was the link,
    # and that the keyword rows (which DO cascade) went with the memory.
    db.execute("DELETE FROM memory_links WHERE to_id = ?", (coffee,))
    db.execute("DELETE FROM memories WHERE id = ?", (coffee,))
    assert _stored(db, "memories") == 1
    assert _stored(db, "memory_keywords") == 1
    assert _links(db) == []
