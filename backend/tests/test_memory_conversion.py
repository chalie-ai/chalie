"""Feature tests — the first-boot conversion of the previous release's memory.

Every test drives the real :class:`MemoryConversionService` over the real
``MessageProcessor`` spine, the real ``memory_write`` tool and the real SQLite
file of the ``db`` fixture. Zero mocks: the previous release's store is a real
file built with ``sqlite3`` from the two tables the conversion reads
(``memory_graph`` and ``memory_map``, as ``schema.sql`` declares them), laid in
an isolated ``data/`` directory, and the only substitution is the LLM network
boundary (``services.provider_service.build_client``) — the seam the hygiene
exemplar uses — answered by a scripted double.

The double is keyed on the RECORD TEXT each request carries, never on its tool
set: every conversion turn has the same three memory tools and the same system
prompt, so the ``fact …`` / ``episode …`` lines are the only thing that tells one
batch's turn from another's. The store is seeded newest-id-first, so a batch that
arrives in id order proves the service's ``ORDER BY id`` rather than the order
the rows were written in.

The seed is a WAL-mode file with the old tables, as a shipped release's database
is, and it is opened by the service read-only. A WAL database cannot be opened
for reading without SQLite laying its ``-wal``/``-shm`` sidecars beside it, so
what proves the file untouched is the main file's own bytes and stamp — the only
two things the conversion's offset indexes.

Time is pinned by patching ``utc_now`` in the service's OWN namespace (it imports
the symbol, so that is the binding the crash back-off reads). Nothing sleeps and
nothing reads the wall clock, except where a test needs a timezone: the person's
own zone is written through the real telemetry snapshot, the one channel
``locale_service`` reads.
"""

from __future__ import annotations

import sqlite3
import threading
from collections.abc import Callable
from dataclasses import dataclass
from datetime import datetime, timedelta, timezone
from pathlib import Path
from zoneinfo import ZoneInfo

import pytest

from abilities.memory_write import MemoryWrite
from configs.enums.channels import Channel
from models.machine_state import MachineStateRow
from models.provider_request import ProviderRequest
from models.provider_response import ProviderResponse
from services import memory_conversion_service
from services.app_version import get_version, version_sort_key
from services.file_mapper_service import FileMapperService
from services.memory_conversion_service import MemoryConversionService
from services.telemetry_service import TelemetryService
from tests.helpers import drain_background_turns

pytestmark = pytest.mark.unit

# ---------------------------------------------------------------------------
# The shape under test
# ---------------------------------------------------------------------------

#: The LLM network boundary — the only substitution any test below makes.
_BUILD_CLIENT = "services.provider_service.build_client"

#: Durable cursors, spelled exactly as the service keys them in machine state.
#: ``:source`` is the FILE the offset indexes, and the offset only means anything
#: against one file's row order, so the two are seeded together wherever a test
#: starts mid-conversion.
_TURN_ID_KEY = "memory_conversion:turn_id"
_CONVERTED_KEY = "memory_conversion:converted"
_DONE_KEY = "memory_conversion:done"
_SOURCE_KEY = "memory_conversion:source"

#: 3 facts + 22 episodes = 25 records, so one tick is two batches: 20, then 5.
_FACT_COUNT = 3
_EPISODE_COUNT = 22
_RECORDS = _FACT_COUNT + _EPISODE_COUNT
_BATCH_SIZE = 20
_BATCH_TWO_FIRST = _BATCH_SIZE - _FACT_COUNT + 1  # episode 18 opens the second batch
_FIRST_OF_SECOND = _BATCH_SIZE + 1  # record 21, the first of the 5 left over

#: The one episode that carries cues.
_CUES_EPISODE = 4
_CUES = "kayak, saturday"

#: Pinned clock — the crash back-off is measured against it.
_NOW = datetime(2026, 5, 4, 12, 0, 0, tzinfo=timezone.utc)
_PAST_BACKOFF = _NOW + timedelta(hours=1, minutes=1)

#: How a record with no readable timestamp is handed over, spelled as the service
#: spells it.
_NO_DATE = "(no date)"

#: The hour of day each seeded table stamps its records with, in UTC. Episodes are
#: logged late in the evening, which for a person living far east of Greenwich is
#: already the next calendar day; facts are logged in the morning, which stays the
#: same day there. The pair is what the local-day test asserts: dates rendered in
#: the person's zone, record by record — not one blanket shift.
_FACT_AT = "09:00"
_EPISODE_AT = "23:30"

#: The person's zone, written through the real telemetry snapshot the way a
#: frontend heartbeat writes it — the only channel ``locale_service`` reads.
#: UTC+14 year-round, the farthest east a calendar can be.
_PERSON_TZ = ZoneInfo("Pacific/Kiritimati")

#: The tag of the second release this install also has a file for, between the one
#: it upgraded from and the one it is running: its records carry it, the canonical
#: seed's never do.
_MID_TAG = "_MID"

#: The episode the date-rendering test strips its timestamp from. A record with no
#: readable date still converts — and has to say so rather than read as data.
_BLANKED_EPISODE = _EPISODE_COUNT

#: The four memories the scripted model rewrites — two per batch.
_CITY_LINE = "Converted: the person lives in Lisbon"
_KAYAK_LINE = "Converted: the person went kayaking on a Saturday"
_TRAIN_LINE = "Converted: the person took the night train"
_BOOK_LINE = "Converted: the person finished the dune book"

#: The previous release's two memory tables, as ``backend/schema.sql`` declares
#: them. Written by hand rather than provisioned: the conversion reads them with
#: raw SQL, and nothing else in the file is ever looked at.
_OLD_TABLES = """
CREATE TABLE memory_graph (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    created_at        TEXT NOT NULL DEFAULT (datetime('now')),
    last_updated_at   TEXT NOT NULL DEFAULT (datetime('now')),
    subject           TEXT NOT NULL UNIQUE,
    contents          TEXT NOT NULL,
    sourced_from      TEXT NOT NULL DEFAULT '[]',
    indexed_at        TEXT
);

CREATE TABLE memory_map (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    created_at   TEXT NOT NULL DEFAULT (datetime('now')),
    generated_at TEXT NOT NULL DEFAULT (datetime('now')),
    contents     TEXT NOT NULL,
    source       TEXT NOT NULL DEFAULT '',
    cues         TEXT NOT NULL DEFAULT '',
    derived_from TEXT NOT NULL DEFAULT '[]',
    sourced_from TEXT NOT NULL DEFAULT '[]',
    iteration    INTEGER NOT NULL DEFAULT 1,
    indexed_at   TEXT
);
"""


# ---------------------------------------------------------------------------
# The previous release's records, and how each one must render
# ---------------------------------------------------------------------------


def _previous_version() -> str:
    """A version strictly older than the running build — the release this install
    upgraded from. Derived from ``VERSION`` so the test holds whatever the file
    says: the first non-zero core part, read from the right, lowered by one and
    everything after it zeroed — a pre-release of it if the whole core is 0."""
    running = get_version()
    parts = [int(part) for part in running.split("-", 1)[0].split(".")]
    for index in range(len(parts) - 1, -1, -1):
        if parts[index] > 0:
            parts[index] -= 1
            for trailing in range(index + 1, len(parts)):
                parts[trailing] = 0
            older = ".".join(str(part) for part in parts)
            assert version_sort_key(older) < version_sort_key(running)
            return older
    core = ".".join(str(part) for part in parts)
    pre_release = f"{core}-alpha"  # a 0.0.0 build: a pre-release of it is still older
    assert version_sort_key(pre_release) < version_sort_key(running)
    return pre_release


def _between_version() -> str:
    """A version strictly between :func:`_previous_version` and the running build —
    a release this install also has a file for, and the one a fresh read of the
    directory would pick over the file the offset was taken out against."""
    older = _previous_version()
    middle = f"{older}.0"
    assert (
        version_sort_key(older) < version_sort_key(middle) < version_sort_key(get_version())
    ), f"{middle} is not between {older} and {get_version()}"
    return middle


def _fact_subject(record_id: int, tag: str = "") -> str:
    """The ``memory_graph.subject`` of fact *record_id* of the release named *tag*."""
    return f"user.{tag.removeprefix('_').lower()}fact{record_id}"


def _fact_contents(record_id: int, tag: str = "") -> str:
    """The ``memory_graph.contents`` of fact *record_id* of the release named *tag*.

    The tag splices into the marker, so records of another release's file are
    unmistakably theirs: a batch drawn from the wrong file cannot read as this
    one's, and a needle taken from it never matches a request carrying these.
    """
    return f"CONVERT{tag}_FACT_{record_id} the person's fact number {record_id}"


def _episode_contents(record_id: int, tag: str = "") -> str:
    """The ``memory_map.contents`` of episode *record_id* of the release named *tag*."""
    return f"CONVERT{tag}_EPISODE_{record_id:02d} the person's episode number {record_id}"


def _fact_day(record_id: int) -> str:
    """The day fact *record_id* was created on, as the test stores it."""
    return f"2026-01-{record_id:02d}"


def _fact_updated_day(record_id: int) -> str:
    """The day fact *record_id* was last updated on — deliberately another month."""
    return f"2026-06-{record_id:02d}"


def _episode_day(record_id: int) -> str:
    """The day episode *record_id* was created on, as the test stores it."""
    return f"2026-02-{record_id:02d}"


def _person_local_day(record_id: int) -> str:
    """The day episode *record_id* falls on for the person of :data:`_PERSON_TZ`.
    Read straight off the timestamp the seed writes — :data:`_EPISODE_AT` UTC, late
    in an evening — so the expectation cannot drift away from the stored row."""
    logged = datetime.strptime(
        f"{_episode_day(record_id)}T{_EPISODE_AT}:00+00:00", "%Y-%m-%dT%H:%M:%S%z"
    )
    return logged.astimezone(_PERSON_TZ).strftime("%Y-%m-%d")


def _episode_render_day(record_id: int) -> str:
    """The day the local-day test's batch has to show for *record_id*: no day at
    all for the one record whose timestamp was blanked, the person's own for every
    other one."""
    return _NO_DATE if record_id == _BLANKED_EPISODE else _person_local_day(record_id)


def _fact_line(record_id: int, tag: str = "") -> str:
    """The fact record the agent must be handed, line for line."""
    return (
        f"fact {record_id} ({_fact_day(record_id)}, updated "
        f"{_fact_updated_day(record_id)}) {_fact_subject(record_id, tag)}: "
        f"{_fact_contents(record_id, tag)}"
    )


def _episode_line(record_id: int, day: str | None = None, tag: str = "") -> str:
    """The episode record the agent must be handed, without its cues line.
    *day* is the day it renders on — the UTC one the row carries unless a test
    says otherwise."""
    return f"episode {record_id} ({day or _episode_day(record_id)}) {_episode_contents(record_id, tag)}"


def _episode_lines(
    first: int, last: int, *, day_of: Callable[[int], str] = _episode_day, tag: str = ""
) -> list[str]:
    """The episode lines for ids *first*..*last*, cues line included where the
    record carries cues."""
    lines: list[str] = []
    for record_id in range(first, last + 1):
        lines.append(_episode_line(record_id, day_of(record_id), tag))
        if record_id == _CUES_EPISODE:
            lines.append(f"cues: {_CUES}")
    return lines


#: What each of the two batches has to arrive as, in full.
_FIRST_BATCH = "\n".join(
    [_fact_line(n) for n in range(1, _FACT_COUNT + 1)]
    + _episode_lines(1, _BATCH_TWO_FIRST - 1)
)
_SECOND_BATCH = "\n".join(_episode_lines(_BATCH_TWO_FIRST, _EPISODE_COUNT))

#: Routing needles: one record from each batch, and only that batch holds it.
_FIRST = _fact_contents(1)
_SECOND = _episode_contents(_BATCH_TWO_FIRST)


@pytest.fixture
def data_dir(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    """An empty ``data/`` for this test, so the previous-release file lands where
    the service looks for it and the real install is never touched."""
    root = tmp_path / "data"
    root.mkdir()
    monkeypatch.setattr(FileMapperService, "_DATA_DIR", root)
    return root


def _seed_previous_file(
    data_dir: Path,
    *,
    version: str | None = None,
    facts: int = _FACT_COUNT,
    episodes: int = _EPISODE_COUNT,
    tag: str = "",
) -> Path:
    """Lay an older release's ``data/chalie-<version>.sqlite`` with the old tables.

    In WAL journal mode, because that is how a shipped release's database is
    built, and it is the mode that makes the file's row order the thing the
    offset indexes rather than something a writer may reshuffle. *version* names
    the file (default: the release this install upgraded from), *facts* and
    *episodes* size it, and *tag* marks every one of its records as belonging to
    it, so a batch that came from another file cannot be mistaken for this one's.

    Rows go in with explicit ids, highest first: the conversion's ``ORDER BY id``
    is then the only thing that can put record 1 at the top of batch 1.
    """
    path = FileMapperService.get_versioned_db_path(version or _previous_version())
    assert path.parent == data_dir, "the seed did not land in the directory the service globs"
    conn = sqlite3.connect(path)
    try:
        conn.execute("PRAGMA journal_mode=WAL")
        conn.executescript(_OLD_TABLES)
        for record_id in range(facts, 0, -1):
            conn.execute(
                "INSERT INTO memory_graph (id, created_at, last_updated_at, subject, contents)"
                " VALUES (?, ?, ?, ?, ?)",
                (
                    record_id,
                    f"{_fact_day(record_id)}T{_FACT_AT}:00+00:00",
                    f"{_fact_updated_day(record_id)}T{_FACT_AT}:00+00:00",
                    _fact_subject(record_id, tag),
                    _fact_contents(record_id, tag),
                ),
            )
        for record_id in range(episodes, 0, -1):
            conn.execute(
                "INSERT INTO memory_map (id, created_at, contents, source, cues)"
                " VALUES (?, ?, ?, ?, ?)",
                (
                    record_id,
                    f"{_episode_day(record_id)}T{_EPISODE_AT}:00+00:00",
                    _episode_contents(record_id, tag),
                    f"An evening on {_episode_day(record_id)}",
                    _CUES if record_id == _CUES_EPISODE else "",
                ),
            )
        conn.commit()
    finally:
        conn.close()
    return path


def _strip_created_at(path: Path, record_id: int) -> None:
    """Blank one episode's ``created_at`` — the state a record a release wrote
    with no clock left behind it. The row stays a record and still converts."""
    conn = sqlite3.connect(path)
    try:
        conn.execute("UPDATE memory_map SET created_at = '' WHERE id = ?", (record_id,))
        conn.commit()
    finally:
        conn.close()


# ---------------------------------------------------------------------------
# The scripted provider
# ---------------------------------------------------------------------------


def _body(request: ProviderRequest) -> str:
    """Every message's content, concatenated — the payload as one searchable
    string."""
    return "\n".join(str(message.get("content", "")) for message in request.messages)


def _batch_of(request: ProviderRequest) -> str:
    """The old records this request carries, one per line — or ``""`` when it
    carries none.

    A batch is handed over as the turn's raw input, so every record starts a
    line. Rows carried forward through ``## Previous Messages`` are flattened
    onto a single ``[ts] role: …`` line, so they can never be mistaken for the
    batch in hand — the same anchoring the hygiene exemplar uses on its listing.
    """
    return "\n".join(
        line
        for line in _body(request).splitlines()
        if line.startswith(("fact ", "episode ", "cues: "))
    )


def _batches(provider: "_ScriptedProvider") -> list[str]:
    """The distinct batches the provider was asked to convert, oldest first.
    Anything the turn spawns besides its own steps (the thread label, a
    compaction) carries no records and drops out."""
    return list(dict.fromkeys(
        batch for batch in (_batch_of(request) for request in provider.requests) if batch
    ))


@dataclass(frozen=True)
class _Say:
    """Script entry: answer with prose, which settles the batch."""

    text: str


@dataclass(frozen=True)
class _Call:
    """Script entry: answer with one tool call."""

    name: str
    input: dict[str, object]


@dataclass(frozen=True)
class _Crash:
    """Script entry: fail the send outright, as an unreachable provider would."""

    message: str


_Entry = _Say | _Call | _Crash


def _carries(*present: str, without: tuple[str, ...] = ()) -> Callable[[str], bool]:
    """A matcher over the batch in hand."""
    def match(batch: str) -> bool:
        return (
            all(needle in batch for needle in present)
            and not any(needle in batch for needle in without)
        )
    return match


class _Lane:
    """One keyed script: requests whose batch satisfies ``matches`` are served
    from ``entries``, one entry per call, the last entry repeating."""

    def __init__(self, matches: Callable[[str], bool], entries: list[_Entry]) -> None:
        self.matches = matches
        self._entries = entries
        self.served = 0

    def take(self) -> _Entry:
        entry = self._entries[min(self.served, len(self._entries) - 1)]
        self.served += 1
        return entry


class _ScriptedProvider:
    """A scripted double at the ``build_client`` seam.

    Each request is served by the first lane whose matcher accepts its batch;
    anything unmatched is served ``default``. Sends land on the turn's drive
    thread, so the request log is written under a lock.
    """

    def __init__(
        self, lanes: list[_Lane] | None = None, default: _Entry | None = None,
    ) -> None:
        self._lanes = lanes if lanes is not None else []
        self._default = default if default is not None else _Say("- nothing to rewrite")
        self._lock = threading.Lock()
        self.requests: list[ProviderRequest] = []

    def get_context_limit(self) -> int:
        return 120_000

    def send(self, request: ProviderRequest) -> ProviderResponse:
        batch = _batch_of(request)
        with self._lock:
            self.requests.append(request)
            lane = next((cand for cand in self._lanes if cand.matches(batch)), None)
            entry = lane.take() if lane is not None else self._default
        if isinstance(entry, _Crash):
            raise RuntimeError(entry.message)
        if isinstance(entry, _Call):
            return ProviderResponse(
                # Non-empty prose alongside the call: an empty completion would
                # trigger the empty-completion steering path instead.
                text="calling tool",
                model="scripted",
                tool_calls=[{"id": "tc1", "name": entry.name, "input": entry.input}],
                tokens_input=1000,
            )
        return ProviderResponse(text=entry.text, model="scripted", tokens_input=1000)


def _write(line: str, day: str) -> _Call:
    """One scripted ``memory_write``, dated with the day of the record it comes
    from."""
    return _Call(MemoryWrite.NAME, {
        "line": line,
        "body": f"Rewritten from the previous release's store on {day}.",
        "keywords": ["conversion", "memory"],
        "date": day,
    })


def _converted_provider() -> _ScriptedProvider:
    """Both batches converted: two records rewritten, then the line that settles.

    The second batch's lane is listed FIRST, and the first batch's refuses any
    request that also carries it, so a turn that ever saw both batches side by
    side cannot be served the earlier batch's script.
    """
    return _ScriptedProvider([
        _Lane(_carries(_SECOND), [
            _write(_TRAIN_LINE, _episode_day(_BATCH_TWO_FIRST)),
            _write(_BOOK_LINE, _episode_day(_BATCH_TWO_FIRST + 1)),
            _Say("- second batch rewritten"),
        ]),
        _Lane(_carries(_FIRST, without=(_SECOND,)), [
            _write(_CITY_LINE, _fact_day(1)),
            _write(_KAYAK_LINE, _episode_day(_CUES_EPISODE)),
            _Say("- first batch rewritten"),
        ]),
    ])


def _crashing_provider() -> _ScriptedProvider:
    """Every send of the first batch's turn dies, as it does with the provider
    unreachable — the retry ladder spends all its attempts on it, so the turn
    crashes and the tick stops there."""
    return _ScriptedProvider([
        _Lane(_carries(_FIRST), [_Crash("the model refused the first batch")]),
    ])


def _crash_second_provider() -> _ScriptedProvider:
    """Batch 1 converts, then every send of batch 2's turn dies: the tick stops
    having advanced the offset once, which is the half of the crash path a
    first-batch crash cannot show."""
    return _ScriptedProvider([
        _Lane(_carries(_SECOND), [_Crash("the model refused the second batch")]),
        _Lane(_carries(_FIRST, without=(_SECOND,)), [
            _write(_CITY_LINE, _fact_day(1)),
            _write(_KAYAK_LINE, _episode_day(_CUES_EPISODE)),
            _Say("- first batch rewritten"),
        ]),
    ])


def _writes_nothing_provider() -> _ScriptedProvider:
    """Every batch settles on prose and no write at all — a model that ran out of
    steps against a store that refused every one of them, or simply decided the
    records were worthless. Nothing about either batch's text is special, so the
    double needs no lanes: its default answers both."""
    return _ScriptedProvider()


class _Clock:
    """The pinned ``now`` for the crash back-off.

    ``memory_conversion_service`` imports ``utc_now`` into its own namespace, so
    that binding — not ``services.time_utils`` — is what a tick reads. Mutating
    ``now`` between ticks is how a test waits out the hour without sleeping.
    """

    def __init__(self, monkeypatch: pytest.MonkeyPatch, now: datetime) -> None:
        self.now = now
        monkeypatch.setattr(memory_conversion_service, "utc_now", lambda: self.now)


def _scripted(monkeypatch: pytest.MonkeyPatch, provider: _ScriptedProvider) -> None:
    """Answer every client build with *provider*, for the whole test — the turn
    threads build their own client, so the seam must outlive the tick."""
    monkeypatch.setattr(_BUILD_CLIENT, lambda *_args, **_kwargs: provider)


def _cursor(key: str) -> str | None:
    """The live machine-state cursor *key*, read back through the model."""
    row = MachineStateRow.newest_active_by_key(key)
    return None if row is None or not row.value else row.value


def _seed_cursor(key: str, value: str) -> None:
    """Put a durable cursor in place before a tick, through the model the service
    reads it from — so a test starts mid-conversion rather than pretending to."""
    MachineStateRow.store(key=key, value=value, source="test")


def _stored(db: sqlite3.Connection) -> list[tuple[str, str]]:
    """``(happened_on, line)`` of every memory in the new store, oldest id first."""
    return [
        (str(row["happened_on"]), str(row["line"]))
        for row in db.execute(
            "SELECT happened_on, line FROM memories ORDER BY id"
        ).fetchall()
    ]


def _conversion_inputs(db: sqlite3.Connection) -> list[tuple[int, str]]:
    """``(turn_id, content)`` of every conversion-channel input row, oldest first —
    the durable record of the batches the service actually ran."""
    return [
        (int(row["turn_id"]), str(row["content"] or ""))
        for row in db.execute(
            "SELECT turn_id, content FROM transcript "
            "WHERE channel = ? AND role = ? ORDER BY id",
            (Channel.MEMORY_CONVERSION.value, "memory_conversion"),
        ).fetchall()
    ]


def _telemetry_timezone() -> str | None:
    """The zone the last heartbeat left in the snapshot — the one the service
    renders record dates in, and None on a machine that never heard from a
    browser."""
    return TelemetryService.read().timezone


def _logged(caplog: pytest.LogCaptureFixture, level: str, needle: str) -> list[str]:
    """The messages this service logged at *level* carrying *needle*."""
    return [
        record.getMessage()
        for record in caplog.records
        if record.name == memory_conversion_service.__name__
        and record.levelname == level
        and needle in record.getMessage()
    ]


# ---------------------------------------------------------------------------
# 1 — a 25-record store converts in two batches, in order, on one thread
# ---------------------------------------------------------------------------


class TestTwoBatchesInOrder:
    """3 facts and 22 episodes: one tick runs 20 records, then the 5 left over."""

    pytestmark = [pytest.mark.usefixtures("chat_provider")]

    def test_one_tick_drains_both_batches_in_order_on_one_thread_and_stamps_every_cursor(
        self, db: sqlite3.Connection, data_dir: Path, monkeypatch: pytest.MonkeyPatch,
    ) -> None:
        """Both batches reach the model in store order and as one conversation, the
        rewritten memories carry the records' own dates, and the tick ends with the
        offset at 25, the source file pinned and the done marker set.

        The batch text is asserted whole: the facts lead because the service
        reads ``memory_graph`` first, the ids climb because that read is
        ``ORDER BY id``, and the cues line rides only the one record that has them
        — the record set the model rewrites is exactly what it should see. And a
        later batch that opened a fresh thread would lose what the earlier one
        already rewrote, filling the store with near-duplicates, so the two are
        asserted to share the one persisted turn id.
        """
        _Clock(monkeypatch, _NOW)
        source = _seed_previous_file(data_dir)
        provider = _converted_provider()
        _scripted(monkeypatch, provider)
        service = MemoryConversionService()

        assert service.due() is True, "a previous store with records left is not pending"

        status = service.tick()
        drain_background_turns()

        assert status == f"converted={_RECORDS} batches=2"
        assert _batches(provider) == [_FIRST_BATCH, _SECOND_BATCH], (
            "the batches the model saw are not the store's records, in order: "
            f"{_batches(provider)}"
        )
        assert _stored(db) == [
            (_fact_day(1), _CITY_LINE),
            (_episode_day(_CUES_EPISODE), _KAYAK_LINE),
            (_episode_day(_BATCH_TWO_FIRST), _TRAIN_LINE),
            (_episode_day(_BATCH_TWO_FIRST + 1), _BOOK_LINE),
        ], "the scripted memory_write calls did not land, with the record's own date"

        inputs = _conversion_inputs(db)
        assert [content.splitlines()[0] for _turn, content in inputs] == [
            _fact_line(1),
            _episode_line(_BATCH_TWO_FIRST),
        ], f"the two batches did not run in store order: {inputs}"
        turns = {turn for turn, _content in inputs}
        assert len(turns) == 1, f"the two batches opened {len(turns)} threads: {turns}"
        stored = _cursor(_TURN_ID_KEY)
        assert stored is not None, "the conversion turn_id was never persisted"
        assert int(stored) == turns.pop()

        assert _cursor(_CONVERTED_KEY) == str(_RECORDS)
        assert _cursor(_SOURCE_KEY) == source.name, (
            "the file the offset indexes was never pinned, so a second upgrade "
            "could move it onto another record list"
        )
        assert _cursor(_DONE_KEY) is not None, "the conversion never stamped its done marker"
        assert service.due() is False, "a finished conversion is offered again next minute"

    def test_the_first_batch_carries_the_cues_line_of_the_record_that_has_them(
        self, data_dir: Path, monkeypatch: pytest.MonkeyPatch,
    ) -> None:
        """One record of the batch carries cues, and its rendering shows them on
        their own line — the record next to it, with none, shows no cues line.

        Cues are the situational tags the old recall lane searched by and the new
        store has no field for, so they only survive conversion if the batch hands
        them over. Both halves are needed: a renderer that appended an empty
        ``cues:`` line to every episode would read as if it carried them.
        """
        _Clock(monkeypatch, _NOW)
        _seed_previous_file(data_dir)
        provider = _converted_provider()
        _scripted(monkeypatch, provider)

        MemoryConversionService().tick()
        drain_background_turns()

        lines = _batches(provider)[0].splitlines()
        assert lines.index(_episode_line(_CUES_EPISODE)) + 1 == next(
            index for index, line in enumerate(lines) if line == f"cues: {_CUES}"
        ), "the cues line does not follow the episode it belongs to"
        bare = _CUES_EPISODE + 1
        assert lines[lines.index(_episode_line(bare)) + 1] == _episode_line(bare + 1), (
            "an episode with no cues still rendered a cues line"
        )

    def test_a_record_is_rendered_on_the_day_the_person_living_east_of_utc_saw_it(
        self, data_dir: Path, monkeypatch: pytest.MonkeyPatch,
    ) -> None:
        """With a heartbeat from UTC+14 on file, the episodes — logged at 23:30 UTC
        — are handed over on the calendar day AFTER the one their rows carry, while
        the facts, logged at 09:00 UTC, stay on their own day, and the one record
        with no timestamp at all is said to have none.

        ``memory_write`` dates a new memory with the person's local now, so a
        record converted onto the UTC day is filed beside the wrong memories and
        recalled on the wrong anniversary. The facts are the control: a renderer
        that shifted every date, or rendered today rather than the record's day,
        would move them too. And a placeholder that read as a date would hand the
        model a day to file the memory under, which is a lie of its own.
        """
        _Clock(monkeypatch, _NOW)
        assert _telemetry_timezone() is None, "a stale snapshot would already set the zone"
        assert _person_local_day(1) != _episode_day(1), (
            "an episode logged at "
            f"{_EPISODE_AT} UTC no longer rolls over in {_PERSON_TZ.key}, so this "
            "test would prove nothing about local days"
        )
        TelemetryService.write({"timezone": _PERSON_TZ.key})
        source = _seed_previous_file(data_dir)
        _strip_created_at(source, _BLANKED_EPISODE)
        provider = _converted_provider()
        _scripted(monkeypatch, provider)

        MemoryConversionService().tick()
        drain_background_turns()

        local_first = "\n".join(
            [_fact_line(n) for n in range(1, _FACT_COUNT + 1)]
            + _episode_lines(1, _BATCH_TWO_FIRST - 1, day_of=_episode_render_day)
        )
        local_second = "\n".join(
            _episode_lines(_BATCH_TWO_FIRST, _EPISODE_COUNT, day_of=_episode_render_day)
        )
        assert _batches(provider) == [local_first, local_second], (
            "the batch text does not carry the person's own days: "
            f"{_batches(provider)}"
        )


# ---------------------------------------------------------------------------
# 2 — nothing to upgrade from, and everything already upgraded past
# ---------------------------------------------------------------------------


class TestNothingLeftToConvert:
    """No earlier file, or an offset at its end: the job settles, silently."""

    pytestmark = [pytest.mark.usefixtures("chat_provider")]

    def test_with_no_earlier_file_the_tick_marks_done_without_running_a_turn(
        self, db: sqlite3.Connection, data_dir: Path, monkeypatch: pytest.MonkeyPatch,
    ) -> None:
        """Only the running build's own database stands in ``data/``, and the tick
        reports ``no previous database``, fires no provider call, and writes no
        memory.

        The running file is there on purpose: it encodes a version that is not
        *older* than this build, so a selector reading the newest file rather
        than the newest older one would convert the live store into itself.
        """
        _Clock(monkeypatch, _NOW)
        current = FileMapperService.get_versioned_db_path(get_version())
        sqlite3.connect(current).close()
        assert [p.name for p in data_dir.glob("chalie-*")] == [current.name], (
            "the layout is not the one this test is about: nothing older may stand here"
        )
        provider = _converted_provider()
        _scripted(monkeypatch, provider)
        service = MemoryConversionService()

        assert service.due() is True
        assert service.tick() == "no previous database"
        drain_background_turns()

        assert provider.requests == [], (
            f"nothing to convert still fired {len(provider.requests)} provider call(s)"
        )
        assert _stored(db) == [], "a conversion with no source store wrote memories"
        assert _cursor(_SOURCE_KEY) is None, (
            "a file that was never chosen got pinned as the offset's own"
        )
        assert _cursor(_DONE_KEY) is not None
        assert service.due() is False, "the minute gate still opens after the done marker"
        assert service.tick() == "already converted"

    def test_an_offset_at_the_end_of_the_file_settles_the_job_without_a_turn(
        self, db: sqlite3.Connection, data_dir: Path, monkeypatch: pytest.MonkeyPatch,
    ) -> None:
        """The file is there and pinned, its 25 records all converted before — the
        tick reports the offset passing them, fires no provider call and marks the
        job done.

        A tick that looped over an empty slice would settle exactly the same way;
        one that restarted at record 1 would re-hand 25 settled records to the
        model and fill the store with duplicates of memories already made.
        """
        _Clock(monkeypatch, _NOW)
        source = _seed_previous_file(data_dir)
        _seed_cursor(_SOURCE_KEY, source.name)
        _seed_cursor(_CONVERTED_KEY, str(_RECORDS))
        provider = _converted_provider()
        _scripted(monkeypatch, provider)
        service = MemoryConversionService()

        assert service.due() is True, "records left at None is not the same as none left"

        assert service.tick() == f"offset {_RECORDS} passes {_RECORDS} records"
        drain_background_turns()

        assert provider.requests == [], (
            f"an offset past every record still fired {len(provider.requests)} provider call(s)"
        )
        assert _stored(db) == [], "a tick with nothing left to convert wrote memories"
        assert _cursor(_DONE_KEY) is not None
        assert service.due() is False


# ---------------------------------------------------------------------------
# 3 — resuming: the tick starts where the last one stopped
# ---------------------------------------------------------------------------


class TestResumingAtTheOffset:
    """A mid-conversion restart spends its turns on the records still owed."""

    pytestmark = [pytest.mark.usefixtures("chat_provider")]

    def test_a_seeded_offset_hands_over_only_the_records_after_it(
        self, db: sqlite3.Connection, data_dir: Path, monkeypatch: pytest.MonkeyPatch,
    ) -> None:
        """The offset says 20 and the file behind it is pinned: one tick, one turn,
        and what reaches the model is records 21–25 alone. The tick ends with the
        offset at 25 and the job done.

        This is the whole reason the offset exists — a service that re-ran the
        store from record 1 on every fire would rewrite the same memories on
        every boot for the rest of the install's life, and never get to the
        records below the ones it repeated.
        """
        _Clock(monkeypatch, _NOW)
        source = _seed_previous_file(data_dir)
        _seed_cursor(_SOURCE_KEY, source.name)
        _seed_cursor(_CONVERTED_KEY, str(_BATCH_SIZE))
        provider = _converted_provider()
        _scripted(monkeypatch, provider)

        status = MemoryConversionService().tick()
        drain_background_turns()

        assert status == f"converted={_RECORDS} batches=1"
        assert _batches(provider) == [_SECOND_BATCH], (
            f"the resumed tick did not send records {_FIRST_OF_SECOND}-{_RECORDS} alone: "
            f"{_batches(provider)}"
        )
        assert _stored(db) == [
            (_episode_day(_BATCH_TWO_FIRST), _TRAIN_LINE),
            (_episode_day(_BATCH_TWO_FIRST + 1), _BOOK_LINE),
        ], "the records before the offset were rewritten a second time"
        assert _cursor(_CONVERTED_KEY) == str(_RECORDS)
        assert _cursor(_DONE_KEY) is not None, "the resumed tick left the job open"
        assert MemoryConversionService().due() is False


# ---------------------------------------------------------------------------
# 4 — a crashed batch costs that batch, then comes back
# ---------------------------------------------------------------------------


class TestCrashedBatchWaitsThenConverts:
    """A turn that dies holds the job off for an hour and keeps its offset."""

    pytestmark = [pytest.mark.usefixtures("chat_provider")]

    def test_a_crash_costs_only_its_own_batch_and_returns_after_the_back_off(
        self, db: sqlite3.Connection, data_dir: Path, monkeypatch: pytest.MonkeyPatch,
        caplog: pytest.LogCaptureFixture,
    ) -> None:
        """Batch 1 converts, batch 2's turn dies: the ERROR names records 21-25,
        the offset stops at the 20 records that really were converted, and the job
        stays off until the clock passes the back-off hour — after which the retried
        tick hands over those 5 records alone and finishes.

        Silence here is the failure mode that matters — a batch dropped without a
        word leaves a hole in the converted store nothing else reports — and a tick
        that lost what it already paid for is the other half: the advanced offset is
        the only thing standing between an hour's worth of provider calls and the
        memories already in the store. The back-off is what keeps an upgrade's first
        hour from burning a turn a minute on a provider that is down; it must not be
        what loses the records.
        """
        clock = _Clock(monkeypatch, _NOW)
        source = _seed_previous_file(data_dir)
        service = MemoryConversionService()

        _scripted(monkeypatch, _crash_second_provider())
        with caplog.at_level("ERROR", logger=memory_conversion_service.__name__):
            status = service.tick()
            drain_background_turns()

        assert status == f"crashed at records {_FIRST_OF_SECOND}-{_RECORDS} of {_RECORDS}"
        reported = _logged(
            caplog, "ERROR", f"records {_FIRST_OF_SECOND}-{_RECORDS} of {source.name}"
        )
        assert len(reported) == 1, f"expected one ERROR naming the crashed range, got {reported}"
        assert _cursor(_CONVERTED_KEY) == str(_BATCH_SIZE), (
            "a crash in the second batch moved the offset off the first one"
        )
        assert _stored(db) == [
            (_fact_day(1), _CITY_LINE),
            (_episode_day(_CUES_EPISODE), _KAYAK_LINE),
        ], "the batch that converted did not land its memories"
        assert _cursor(_DONE_KEY) is None, "a half-converted store is a finished job"
        assert service.due() is False, "the crashed batch is retried the very next minute"

        clock.now = _PAST_BACKOFF
        assert service.due() is True, "the back-off outlived the hour it is meant to last"

        provider = _converted_provider()
        _scripted(monkeypatch, provider)
        assert service.tick() == f"converted={_RECORDS} batches=1"
        drain_background_turns()

        assert _batches(provider) == [_SECOND_BATCH], (
            f"the retried tick did not resume at record {_FIRST_OF_SECOND}: "
            f"{_batches(provider)}"
        )
        assert _cursor(_CONVERTED_KEY) == str(_RECORDS)
        assert _cursor(_DONE_KEY) is not None
        assert service.due() is False

    def test_an_unreadable_previous_file_is_logged_once_and_retried_after_the_back_off(
        self, db: sqlite3.Connection, data_dir: Path, monkeypatch: pytest.MonkeyPatch,
        caplog: pytest.LogCaptureFixture,
    ) -> None:
        """The previous release's file is not a database. The tick logs one ERROR
        naming it, runs no turn, leaves the job open, and holds it off for the
        back-off hour like a crashed batch — an unreadable file is a failure to
        retry, not a reason to log the same ERROR every minute or to give up.
        """
        clock = _Clock(monkeypatch, _NOW)
        source = FileMapperService.get_versioned_db_path(_previous_version())
        assert source.parent == data_dir
        source.write_bytes(b"not a database")
        provider = _converted_provider()
        _scripted(monkeypatch, provider)
        service = MemoryConversionService()

        with caplog.at_level("ERROR", logger=memory_conversion_service.__name__):
            assert service.tick() == "source unreadable"
            drain_background_turns()

        assert len(_logged(caplog, "ERROR", source.name)) == 1
        assert provider.requests == [], "an unreadable file still fired a provider call"
        assert _stored(db) == []
        assert _cursor(_DONE_KEY) is None, "an unreadable file ended the conversion for good"
        assert service.due() is False, "the unreadable file is re-read the very next minute"

        clock.now = _PAST_BACKOFF
        assert service.due() is True, "the back-off outlived the hour it is meant to last"


# ---------------------------------------------------------------------------
# 5 — the file behind the offset never changes, and is the only file read
# ---------------------------------------------------------------------------


class TestPinnedSourceStaysTheSource:
    """A second upgrade mid-conversion must not move the records under the offset."""

    pytestmark = [pytest.mark.usefixtures("chat_provider")]

    def test_a_newer_older_file_never_replaces_the_pinned_source(
        self, db: sqlite3.Connection, data_dir: Path, monkeypatch: pytest.MonkeyPatch,
        caplog: pytest.LogCaptureFixture,
    ) -> None:
        """The first tick finds the release it upgraded from, pins it and crashes on
        batch 1 — the ERROR naming records 1-20, the offset unset, nothing written.
        A release between that file and this build then lands in ``data/``, and the
        retried tick after the back-off converts the records of the PINNED file: the
        newer file's own records never reach the model.

        The offset is a position in one file's row order. Re-resolving it against
        the newest older file mid-run would index a different list of records
        entirely, skipping and repeating rows across the two releases. The added
        file is there to be picked — it is the one the selector now answers with:
        without it, this test would pass however the source was chosen.
        """
        clock = _Clock(monkeypatch, _NOW)
        pinned = _seed_previous_file(data_dir)
        service = MemoryConversionService()

        _scripted(monkeypatch, _crashing_provider())
        with caplog.at_level("ERROR", logger=memory_conversion_service.__name__):
            status = service.tick()
            drain_background_turns()

        assert status == f"crashed at records 1-{_BATCH_SIZE} of {_RECORDS}"
        reported = _logged(caplog, "ERROR", f"records 1-{_BATCH_SIZE} of {pinned.name}")
        assert len(reported) == 1, f"expected one ERROR naming the crashed range, got {reported}"
        assert _cursor(_CONVERTED_KEY) is None, "a crashed batch advanced the offset"
        assert _stored(db) == [], "the crashed tick still wrote memories"
        assert _cursor(_SOURCE_KEY) == pinned.name, "the crashed tick never pinned its file"
        assert service.due() is False, "the crashed batch is retried the very next minute"

        newer = _seed_previous_file(
            data_dir, version=_between_version(), facts=2, episodes=0, tag=_MID_TAG
        )
        assert _cursor(_SOURCE_KEY) == pinned.name, (
            f"laying {newer.name} beside the data dir re-resolved the pinned source"
        )

        clock.now = _PAST_BACKOFF
        assert service.due() is True, "the back-off outlived the hour it is meant to last"
        provider = _converted_provider()
        _scripted(monkeypatch, provider)
        assert service.tick() == f"converted={_RECORDS} batches=2"
        drain_background_turns()

        assert _batches(provider) == [_FIRST_BATCH, _SECOND_BATCH], (
            "the retried tick converted another release's records: "
            f"{_batches(provider)}"
        )
        assert _cursor(_SOURCE_KEY) == pinned.name
        assert _cursor(_CONVERTED_KEY) == str(_RECORDS)
        assert _cursor(_DONE_KEY) is not None
        assert [line for _day, line in _stored(db)] == [
            _CITY_LINE,
            _KAYAK_LINE,
            _TRAIN_LINE,
            _BOOK_LINE,
        ]


class TestPreviousFileStaysUntouched:
    """The offset is a stable cursor because the file behind it never moves."""

    pytestmark = [pytest.mark.usefixtures("chat_provider")]

    def test_a_full_conversion_leaves_the_previous_file_byte_for_byte(
        self, data_dir: Path, monkeypatch: pytest.MonkeyPatch,
    ) -> None:
        """After converting all 25 records of a WAL-mode file, that file is
        identical: same bytes, same modification stamp.

        The cursor indexes the file's own row order, so any rewrite — even
        SQLite's own bookkeeping on a connection opened for writing — could
        reorder it and silently skip or repeat records. Only a read-only open
        keeps the offset meaningful across ticks and across crashes, and a WAL
        database cannot be read at all without SQLite laying its ``-wal`` and
        ``-shm`` sidecars beside the file, so the main file's bytes and stamp are
        the whole of the claim.
        """
        _Clock(monkeypatch, _NOW)
        path = _seed_previous_file(data_dir)
        before = path.read_bytes()
        assert before[18:20] == b"\x02\x02", (
            "the seed is not a WAL-mode database (SQLite's own header says otherwise), "
            "so this does not test the files an upgrade actually leaves behind"
        )
        stamp = path.stat().st_mtime_ns
        service = MemoryConversionService()
        _scripted(monkeypatch, _converted_provider())

        assert service.tick() == f"converted={_RECORDS} batches=2"
        drain_background_turns()

        assert path.read_bytes() == before, "the conversion wrote to the previous release's file"
        assert path.stat().st_mtime_ns == stamp, "the previous release's file was rewritten"


# ---------------------------------------------------------------------------
# 6 — a batch that converts to nothing is said out loud, and costs nothing
# ---------------------------------------------------------------------------


class TestBatchThatWroteNothing:
    """Completion with no memory written is reported by range, not swallowed."""

    pytestmark = [pytest.mark.usefixtures("chat_provider")]

    def test_a_completed_batch_that_wrote_nothing_warns_by_range_and_advances(
        self, db: sqlite3.Connection, data_dir: Path, monkeypatch: pytest.MonkeyPatch,
        caplog: pytest.LogCaptureFixture,
    ) -> None:
        """Both turns settle and neither writes: one WARNING per batch naming the
        record range it let go of, the offset at 25 and the job done.

        The turn COMPLETED, so the records are consumed as far as the conversion
        is concerned and will never be handed over again — the log is the only
        trace that 25 of them produced nothing. The offset still advancing is half
        the assertion: a job that stuck on a batch the model found worthless would
        never reach the records under it.
        """
        _Clock(monkeypatch, _NOW)
        source = _seed_previous_file(data_dir)
        _scripted(monkeypatch, _writes_nothing_provider())

        with caplog.at_level("WARNING", logger=memory_conversion_service.__name__):
            status = MemoryConversionService().tick()
            drain_background_turns()

        assert status == f"converted={_RECORDS} batches=2"
        assert _stored(db) == [], "the script wrote nothing, yet the store filled"
        for first, last in ((1, _BATCH_SIZE), (_FIRST_OF_SECOND, _RECORDS)):
            warned = _logged(caplog, "WARNING", f"records {first}-{last} of {source.name}")
            assert len(warned) == 1, (
                f"expected one WARNING naming records {first}-{last} of {source.name}, "
                f"got {warned}"
            )
        assert _cursor(_CONVERTED_KEY) == str(_RECORDS), (
            "a batch that wrote nothing was counted as unconverted"
        )
        assert _cursor(_DONE_KEY) is not None
        assert MemoryConversionService().due() is False
