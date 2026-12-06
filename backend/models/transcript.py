"""Active-record model for one ``transcript`` row.

Pure CRUD (Rule-3 depth): holds no ``mp``, imports no service, never emits WS,
never reaches upstream. It owns EVERY piece of ``transcript``-table SQL — the
row-shape reads/writes flow through the inherited active-record engine
(``Transcript.filter(...).get()`` / ``Transcript(...).save()``), and the
aggregate/feed shapes a generic builder cannot express (MAX / DISTINCT /
GROUP BY / HAVING / correlated settle subselect) live here as named
classmethods running their own parametrized SQL on the bound connection
(§2.6). Cross-table effects (GC of tool_calls/episodes, document links,
location backfill) belong to the service layer — this model
only touches its own table.
"""

from __future__ import annotations

from datetime import datetime, timedelta, timezone
from typing import ClassVar, Self, cast

from configs.enums.channels import DELEGATE_CHANNEL_SPAN
from models.model import Model

# How long after a call's ``ended_at`` its child's input row may still land. A
# finished call stamps ``ended_at`` after its child turn opened, but the boot
# backfill closes a call a crash left open at its own ``created_at`` — while the
# child row lands after the call opened, by the delegate's pre-flight plus however
# long its ``BEGIN IMMEDIATE`` waited on the write lock.
_CHILD_ROW_LAG = timedelta(minutes=1)


def _row_time(stamp: str, shift: timedelta = timedelta()) -> str:
    """A ``tool_calls`` timestamp moved by ``shift``, in the shape SQLite's
    ``datetime('now')`` gives ``transcript.created_at`` — UTC, truncated to whole
    seconds — so it compares as text against that column. A stamp with no
    offset is the schema default's, already UTC; an unparseable one raises."""
    at = datetime.fromisoformat(stamp)
    if at.tzinfo is not None:
        at = at.astimezone(timezone.utc)
    return (at + shift).strftime("%Y-%m-%d %H:%M:%S")


class Transcript(Model):
    """One ``transcript`` row: the persistent conversation record."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id", "channel", "role", "content", "tool_call_id", "tool_name",
        "internal", "deliberation_score", "created_at", "xml_migrated",
        "location_lat", "location_lon", "location_name", "turn_id", "settled",
        "joined", "thread_id",
    )

    @classmethod
    def get_table(cls) -> str:
        return "transcript"

    channel: str
    role: str
    content: str
    tool_call_id: str | None
    tool_name: str | None
    internal: int
    deliberation_score: float | None
    created_at: str
    xml_migrated: int
    location_lat: float | None
    location_lon: float | None
    location_name: str | None
    turn_id: int | None
    settled: int
    joined: int
    thread_id: int | None

    # settle0 — the FIRST assistant row of a turn with settled=1: the boundary
    # between a turn's main exchange and its fork continuation. Each provider
    # call writes its own assistant row; only the exchange's terminal call (the
    # one with no tool calls, or one that answered while closing its plan) is
    # stamped settled=1. No alias needed — every
    # query below is single-table.
    _SETTLE_PREDICATE: ClassVar[str] = "role = 'assistant' AND settled = 1"

    # NULL-safe turn key. Legacy rows carry a NULL turn_id; -id is negative so
    # it never collides with a positive turn_id and sorts older than every chain
    # turn — each legacy row becomes its own singleton turn in chronological
    # order (§6.1).
    _TURN_KEY: ClassVar[str] = "COALESCE(turn_id, -id)"

    _PREVIEW_CHARS: ClassVar[int] = 200

    UNCATEGORISED: ClassVar[str] = "none"
    """What a feed caller passes as ``project`` for the group no project files:
    the threads whose ``project_id`` is NULL, a turn with no ``threads`` row of
    its own included. Any other value of ``project`` is one project's id."""

    # ── turn-id allocation (§6.8, atomic in a single-writer begin()) ─────────

    @classmethod
    def next_turn_id(cls, turn_id: int | None, channel: str) -> int:
        """Resolve the turn to write on: ``turn_id`` verbatim when supplied (a
        reply appending to an existing thread), else the channel's next turn —
        ``MAX(turn_id)+1`` (``1`` on an empty channel). The COALESCE formula is
        the single canonical allocation; atomicity comes from the single-writer
        ``begin()`` transaction, not a Python lock (§6.8)."""
        row = cls._bound_connection().execute(
            "SELECT COALESCE(?, (SELECT COALESCE(MAX(turn_id), 0) + 1 "
            "FROM transcript WHERE channel = ?))",
            (turn_id, channel),
        ).fetchone()
        return int(row[0])

    # ── settle boundary + deliberation columns ──────────────────────────────

    @classmethod
    def settle0(cls, channel: str, turn_id: int) -> int | None:
        """``id`` of the turn's settle0 (its first settled assistant row), or
        None for a turn that has not settled yet (in-progress/failed)."""
        row = cls._bound_connection().execute(
            f"SELECT MIN(id) FROM transcript WHERE channel = ? AND turn_id = ? "
            f"AND {cls._SETTLE_PREDICATE}",
            (channel, turn_id),
        ).fetchone()
        return int(row[0]) if row and row[0] is not None else None

    @classmethod
    def first_id(cls, channel: str, turn_id: int, *, above: int = 0) -> int | None:
        """``id`` of the turn's first row past ``above``, or None when it has
        none. With the default ``above`` it is the turn's opening row, the
        record id other tables find a thread by. Mirrors :meth:`settle0`'s
        style."""
        row = cls._bound_connection().execute(
            "SELECT MIN(id) FROM transcript WHERE channel = ? AND turn_id = ? AND id > ?",
            (channel, turn_id, above),
        ).fetchone()
        return int(row[0]) if row and row[0] is not None else None

    @classmethod
    def last_id(cls, channel: str, turn_id: int) -> int | None:
        """``id`` of the turn's last row, or None when it has none. Mirrors
        :meth:`first_id`'s style."""
        row = cls._bound_connection().execute(
            "SELECT MAX(id) FROM transcript WHERE channel = ? AND turn_id = ?",
            (channel, turn_id),
        ).fetchone()
        return int(row[0]) if row and row[0] is not None else None

    @classmethod
    def last_answer_id(cls, channel: str, turn_id: int) -> int | None:
        """``id`` of the turn's newest settled assistant row — the answer its
        latest completed exchange ended on — or None for a turn that never
        settled. Mirrors :meth:`settle0`'s style."""
        row = cls._bound_connection().execute(
            f"SELECT MAX(id) FROM transcript WHERE channel = ? AND turn_id = ? "
            f"AND {cls._SETTLE_PREDICATE}",
            (channel, turn_id),
        ).fetchone()
        return int(row[0]) if row and row[0] is not None else None

    @classmethod
    def ids_for_turn(cls, channel: str, turn_id: int) -> list[int]:
        """Every transcript row id for ``(channel, turn_id)``, ordered by
        ``id`` ascending — the act-trail anchor lookup. Empty list when the
        turn has no rows yet (in-progress). Mirrors :meth:`settle0`'s style."""
        rows = cls._bound_connection().execute(
            "SELECT id FROM transcript WHERE channel = ? AND turn_id = ? ORDER BY id",
            (channel, turn_id),
        ).fetchall()
        return [int(r[0]) for r in rows]

    @classmethod
    def joined_since(cls, channel: str, turn_id: int, after_id: int) -> list[Self]:
        """The joined input rows of ``(channel, turn_id)`` written after
        ``after_id``, oldest-first — the messages sent into the working turn
        that its running exchange has not read yet."""
        return (
            cls.filter("channel", channel)
            .filter("turn_id", turn_id)
            .filter("joined", 1)
            .filter("id", after_id, ">")
            .order_by("id ASC")
            .get()
        )

    def set_deliberation_score(self, score: float) -> Self:
        """Persist this row's per-turn deliberation score — the value that
        drives thinking-level selection (§6.12). Read back via the
        ``deliberation_score`` column."""
        self.deliberation_score = score
        return self.save()

    # ── channel/turn aggregates (feed + subconscious cursors) ────────────────

    @classmethod
    def last_user_message_at(cls) -> str | None:
        """``created_at`` of the most recent user-role row (subconscious
        user-active gate), or None when no user row exists."""
        row = cls._bound_connection().execute(
            "SELECT MAX(created_at) FROM transcript WHERE role = 'user'",
        ).fetchone()
        return cast("str | None", row[0]) if row else None

    @classmethod
    def distinct_channels(cls) -> list[str]:
        """Every channel present in the transcript (migration/GC discovery)."""
        rows = cls._bound_connection().execute(
            "SELECT DISTINCT channel FROM transcript ORDER BY channel",
        ).fetchall()
        return [cast("str", r[0]) for r in rows]

    # ── thread feed (collapsed, turn-keyed) ──────────────────────────────────

    @classmethod
    def count_turns(cls, channel: str, *, exclude_roles: tuple[str, ...] = (),
                    query: str = "", archived: bool | None = None,
                    project: int | str | None = None) -> int:
        """Distinct turn count for a channel (NULL-safe ``_TURN_KEY``) — the
        feed's pagination total. A non-empty ``query`` counts only threads
        matching the search filter; ``archived`` True counts only the archived
        threads, False only the rest, None both; ``project`` counts one
        project's threads, :attr:`UNCATEGORISED` the unfiled ones, None
        every group."""
        role_filter = "".join(" AND role != ?" for _ in exclude_roles)
        having, having_params = cls._thread_query_filter(query, archived=archived, project=project)
        row = cls._bound_connection().execute(
            f"SELECT COUNT(*) FROM (SELECT 1 FROM transcript "
            f"WHERE channel = ?{role_filter} GROUP BY {cls._TURN_KEY}{having})",
            (channel, *exclude_roles, *having_params),
        ).fetchone()
        return int(row[0]) if row and row[0] is not None else 0

    @classmethod
    def recent_threads(cls, channel: str, *, exclude_roles: tuple[str, ...] = (),
                       limit: int = 20, offset: int = 0, query: str = "",
                       archived: bool | None = None,
                       project: int | str | None = None,
                       ) -> list[dict[str, object]]:
        """Thread-level metadata for the collapsed feed: one summary per thread
        (turn_id), ordered by last activity (``MAX(id)``). Each dict carries
        ``turn_id``, ``last_activity_at``, ``last_row_id``, ``row_count`` and
        ``preview`` (first row's content, truncated). Legacy NULL-turn_id rows
        each form their own singleton thread via ``_TURN_KEY``. A non-empty
        ``query`` restricts the page to threads with a matching user-role row;
        ``archived`` True pages only the archived threads, False only the
        rest, None both; ``project`` pages one project's threads,
        :attr:`UNCATEGORISED` the unfiled ones, None every group.
        Page-position facts (total, has-more) come from :meth:`count_turns` —
        the one authority — so this returns the page and nothing else."""
        role_filter = "".join(" AND role != ?" for _ in exclude_roles)
        having, having_params = cls._thread_query_filter(query, archived=archived, project=project)
        conn = cls._bound_connection()
        page_keys = [
            int(r[0]) for r in conn.execute(
                f"SELECT {cls._TURN_KEY} AS k FROM transcript "
                f"WHERE channel = ?{role_filter} "
                f"GROUP BY k{having} ORDER BY MAX(id) DESC LIMIT ? OFFSET ?",
                (channel, *exclude_roles, *having_params, limit, offset),
            ).fetchall()
        ]
        if not page_keys:
            return []

        placeholders = cls._placeholders(len(page_keys))
        meta_rows = conn.execute(
            f"SELECT {cls._TURN_KEY} AS k, MAX(id) AS last_id, MAX(created_at) AS last_ts, "
            f"COUNT(*) AS cnt "
            f"FROM transcript "
            f"WHERE channel = ?{role_filter} AND {cls._TURN_KEY} IN ({placeholders}) "
            f"GROUP BY k",
            (channel, *exclude_roles, *page_keys),
        ).fetchall()
        first_rows = conn.execute(
            f"SELECT {cls._TURN_KEY} AS k, content FROM transcript "
            f"WHERE channel = ?{role_filter} AND {cls._TURN_KEY} IN ({placeholders}) "
            f"GROUP BY k ORDER BY MIN(id) ASC",
            (channel, *exclude_roles, *page_keys),
        ).fetchall()

        meta: dict[int, dict[str, object]] = {}
        for r in meta_rows:
            key = int(r[0])
            meta[key] = {
                "last_activity_at": r[2],
                "last_row_id": int(r[1]),
                "row_count": int(r[3]),
            }
        first_content: dict[int, str] = {
            int(r[0]): cast("str", r[1] or "")[:cls._PREVIEW_CHARS] for r in first_rows
        }

        threads: list[dict[str, object]] = [
            {
                "turn_id": key if key > 0 else None,
                "last_activity_at": meta.get(key, {}).get("last_activity_at"),
                "last_row_id": meta.get(key, {}).get("last_row_id", 0),
                "row_count": meta.get(key, {}).get("row_count", 0),
                "preview": first_content.get(key, ""),
            }
            for key in page_keys
        ]
        threads.sort(key=lambda t: cast("int", t.get("last_row_id") or 0), reverse=True)
        return threads

    @classmethod
    def by_turn(cls, channel: str, turn_id: int) -> list[dict[str, object]]:
        """Every row of one thread (``channel``/``turn_id``), oldest-first, as
        plain column dicts — the expand-on-click / turn-serialisation payload
        the REST reads (``TurnSerializerService.serialize``) and the
        ``delegate:thread_gist`` prompt project. The WHOLE turn, no settle0
        floor: the caller tags rows past settle0 itself. Dict-shaped (like
        ``recent_threads``) because every consumer treats rows as
        ``r['id']``/``r['role']``/``r['content']``/``r['created_at']``."""
        return [
            row.to_dict()
            for row in cls.filter("channel", channel)
            .filter("turn_id", turn_id)
            .order_by("id ASC")
            .get()
        ]

    @classmethod
    def delegate_turns(
        cls, calls: dict[int, tuple[str, str | None]],
    ) -> dict[int, dict[str, object]]:
        """The watchable delegate turn each call spawned, keyed by its
        ``tool_calls`` id: ``{"channel", "turn_id"}`` read off the child's input
        row, whose ``tool_call_id`` holds the caller's call id as text.

        ``calls`` maps each id to its ``(created_at, ended_at)``. A child row is
        written after its call opened and, unless a message the call queued
        opened it later, before it ended, so the read is bounded to the
        batch's span — earliest open to latest end, open-ended when any
        ``ended_at`` is ``None``: that call still runs, or the caller passes
        ``None`` to find a turn its queued message opened later — and to the
        delegate channels' range of the
        ``(channel, created_at)`` index (every subagent has a channel of its
        own, so they cannot be listed): ``tool_call_id`` is unindexed.
        A call with no such row (not a delegate, not yet started, or purged by
        retention) is simply absent. Empty input short-circuits to ``{}``."""
        if not calls:
            return {}
        sql = (
            f"SELECT tool_call_id, channel, turn_id FROM transcript "
            f"WHERE channel >= ? AND channel < ? "
            f"AND tool_call_id IN ({cls._placeholders(len(calls))}) AND created_at >= ?"
        )
        params = [*DELEGATE_CHANNEL_SPAN, *(str(i) for i in calls), min(_row_time(c) for c, _ in calls.values())]
        ended = [e for _, e in calls.values() if e is not None]
        if len(ended) == len(calls):
            sql += " AND created_at <= ?"
            params.append(max(_row_time(e, _CHILD_ROW_LAG) for e in ended))
        rows = cls._bound_connection().execute(sql, params).fetchall()
        return {int(r[0]): {"channel": r[1], "turn_id": r[2]} for r in rows}

    @classmethod
    def turn_scope_ids(cls, ids: list[int]) -> list[int]:
        """Every transcript id that shares a turn with any of the given ids.

        Given a mixed set of transcript row ids, return every transcript id
        belonging to the same turn(s). Rows whose ``turn_id`` is NULL (e.g.
        skip_transcript channels) are excluded from the turn-key lookup; if
        every input row has a NULL turn_id the input list is returned
        unchanged as a fallback. Ordered by ``id`` ascending. Empty input
        short-circuits to ``[]``."""
        if not ids:
            return []
        conn = cls._bound_connection()
        placeholders = cls._placeholders(len(ids))
        channel_turn_rows = conn.execute(
            f"SELECT DISTINCT channel, turn_id FROM transcript "
            f"WHERE id IN ({placeholders}) AND turn_id IS NOT NULL",
            tuple(ids),
        ).fetchall()
        if not channel_turn_rows:
            return list(ids)
        # Row-value IN needs each element parenthesised — ``(?,?),(?,?)`` — not a
        # flat ``?,?`` list (SQLite: "IN(...) element has 1 term - expected 2").
        scope_placeholders = ",".join("(?,?)" for _ in channel_turn_rows)
        scope_ids = conn.execute(
            f"SELECT id FROM transcript "
            f"WHERE (channel, turn_id) IN ({scope_placeholders}) "
            f"ORDER BY id",
            tuple(c for pair in channel_turn_rows for c in pair),
        ).fetchall()
        if not scope_ids:
            return list(ids)
        return [int(r[0]) for r in scope_ids]

    # ── off-turn GC (unlinked-transcript sweep) ──────────────────────────────

    # Retention purges a transcript row once it ages past this window AND no
    # live episode still cites it — the age floor that keeps a fresh
    # turn from disappearing out from under an in-flight
    # recall. Mirrors ``ToolCall.ORPHAN_GC_AFTER_DAYS`` in spirit (same window,
    # same "age + no live reference" shape) but is its own constant since the
    # two tables decay on independent conditions.
    UNLINKED_GC_AFTER_DAYS: ClassVar[int] = 90

    @classmethod
    def unlinked_ids(cls) -> list[int]:
        """``id``s of transcript rows unlinked from any live episode, once
        aged past :attr:`UNLINKED_GC_AFTER_DAYS` — the read half of the GC
        sweep. Split from the delete so the caller
        (:class:`~services.garbage_collector_service.GarbageCollectorService`)
        can pre-clear each doomed id's anchored ``tool_calls`` rows BEFORE
        deleting the transcript rows themselves: ``tool_calls.transcript_id``
        is a foreign key with no ON DELETE cascade (a deliberate schema
        choice — a cascade would need a SQLite table rebuild and would
        change every other transcript-delete path's semantics), so with
        ``PRAGMA foreign_keys=ON`` the parent row cannot be deleted while a
        child still anchors to it. Both sweeps then run off this SAME id set
        inside one transaction, so the two tables never observe a
        half-swept state.

        A row is a candidate when it is older than the window AND cited by
        no live episode's ``transcript_ids`` JSON array (a ``json_each``
        membership test — never the ``transcript_id_start``/``_end`` range,
        which is a min/max convenience column, not a citation proxy). A
        settled row (a turn's settle0 boundary, :attr:`_SETTLE_PREDICATE`) is
        additionally protected: it is retained whenever its ``(channel,
        turn_id)`` still holds another row that is itself too young to be a
        candidate or is episode-cited, so a partially-swept turn never loses
        the :meth:`settle0` its surviving rows are read against (the history
        floor, the thread-gist prompt). A turn that is candidate in full —
        every one of its rows old and uncited — has no such surviving sibling,
        so its settle row is included with the rest. Legacy NULL-``turn_id``
        rows carry no turn and so no such protection.

        Two deliberate shapes keep this scan-bound at production row counts
        instead of minutes: the age filter compares ``created_at`` directly
        against ``datetime('now', ?)`` rather than wrapping the column in
        ``julianday(...)`` — the column is ``transcript.created_at``'s
        SQLite-native ``datetime('now')`` space-separated shape (the write
        path never sets it itself; :meth:`~models.model.Model._fields`
        omits an unset attribute from the INSERT, so the column ``DEFAULT``
        always fires), so plain lexicographic TEXT comparison already equals
        chronological order and the RHS — a constant with no column
        reference — is evaluated once per statement rather than once per
        row, unlike a function wrapped around the column, which defeats
        that and forces a full scan of every row through the function.
        Second, the two episode-citation checks share one ``cited`` CTE
        (forced ``MATERIALIZED`` so SQLite builds it exactly once) instead
        of each row re-running its own correlated ``episodes`` ×
        ``json_each`` scan; ``NOT IN`` against it is safe because
        ``episodes.transcript_ids`` is a JSON array of integer ids, so
        ``j.value`` is never NULL."""
        cutoff = f"-{cls.UNLINKED_GC_AFTER_DAYS} days"
        rows = cls._bound_connection().execute(
            "WITH cited(id) AS MATERIALIZED ("
            "  SELECT j.value FROM episodes e, json_each(e.transcript_ids) j "
            "  WHERE e.deleted_at IS NULL"
            ") "
            "SELECT id FROM transcript "
            "WHERE created_at < datetime('now', ?) "
            "  AND transcript.id NOT IN (SELECT id FROM cited) "
            f"  AND (NOT ({cls._SETTLE_PREDICATE}) "
            "       OR turn_id IS NULL "
            "       OR NOT EXISTS (SELECT 1 FROM transcript t2 "
            "                      WHERE t2.channel = transcript.channel "
            "                        AND t2.turn_id = transcript.turn_id "
            "                        AND t2.id != transcript.id "
            "                        AND (t2.created_at >= datetime('now', ?) "
            "                             OR t2.id IN (SELECT id FROM cited))))",
            (cutoff, cutoff),
        ).fetchall()
        return [int(r[0]) for r in rows]

    @classmethod
    def delete_by_ids(cls, ids: list[int]) -> int:
        """Hard-delete transcript rows by explicit ``id`` list — the write
        half of the :meth:`unlinked_ids` GC pair (see there for why the sweep
        is split in two). Binds the whole id list as ONE JSON-array
        parameter matched via ``json_each`` rather than one ``?`` per id
        (the codebase's sanctioned shape for a large IN-list, e.g. the
        episode-citation check in :meth:`unlinked_ids` itself), since a
        first-run sweep's candidate set can exceed SQLite's bound-variable
        limit. Empty ``ids`` is a clean no-op — no query runs. Single
        autocommitting DELETE on the bound connection; the caller wraps this
        together with the ``tool_calls`` pre-clear in one
        ``Database.transaction()`` (I6 — ``Database`` owns multi-write
        transactions). Returns rows deleted."""
        return cls._delete_where_in_json("id", ids)

    # ── SQL fragment builders (shared, no duplication) ───────────────────────

    # A turn's trailing, reply-less exchange whose most recent turn_executions
    # row ended cancelled (MessageProcessor._step's cancel checkpoint discards
    # the in-flight response before any reply row is stored, §2.7) — excluded
    # from the feed so it never surfaces as a dangling, unanswered thread.
    # ``MAX(CASE WHEN role != 'user' OR joined = 1 THEN 1 ELSE 0 END) = 0``
    # means every row in the turn-group is a plain role='user' input — zero
    # assistant/tool content and nothing joined mid-turn. A message joined
    # into the turn before the cancel landed keeps the thread visible, the
    # same rule as ``TurnExecution.cancelled_orphan_cutoff``: the cancel
    # strands it unanswered, and hiding it would lose the user's own words.
    # Any real assistant/tool content already written — including a provider
    # call's empty assistant row carrying its tool calls — likewise leaves a
    # partially-completed turn alone per existing doctrine. The turns whose
    # latest turn_executions row is cancelled form one uncorrelated set, built
    # once per query in a single pass over turn_executions and probed per row
    # by (channel, turn_id) — ``turn_id`` is a per-channel counter, so the
    # channel is part of the key. A per-row correlated subquery here re-scans
    # turn_executions for every transcript row, a cost that grows with history
    # length squared. COALESCE to 0 guards legacy NULL-``turn_id`` rows (no
    # turn_executions row exists for them at all): an IN test on a NULL
    # ``turn_id`` is NULL, not FALSE, and HAVING drops NULL rows just like
    # FALSE ones — silently excluding every legacy singleton thread from the
    # feed.
    _CANCELLED_ORPHAN_HAVING: ClassVar[str] = (
        "NOT (MAX(CASE WHEN role != 'user' OR joined = 1 THEN 1 ELSE 0 END) = 0 "
        "AND MAX(COALESCE((channel, turn_id) IN (SELECT te.channel, te.turn_id "
        "FROM turn_executions te WHERE te.state = 'cancelled' AND te.id IN "
        "(SELECT MAX(id) FROM turn_executions GROUP BY channel, turn_id)), 0)) = 1)"
    )

    # A thread matches a search term when either its user-role content or its
    # (LLM-generated) label carries it. The label half is a correlated
    # subquery on the thread each row points at (``threads.summary``). A
    # legacy NULL-turn_id singleton has no thread, so this matches nothing for
    # those. Wrapped in MAX(COALESCE(..., 0)) like ``_CANCELLED_ORPHAN_HAVING``:
    # a per-row test aggregated across the GROUP, since HAVING cannot reference
    # a non-aggregated, non-grouped column directly. It stays correlated
    # because each row's lookup is a single primary-key read of ``threads``.
    _GIST_MATCH: ClassVar[str] = (
        "MAX(COALESCE((SELECT 1 FROM threads th WHERE th.id = transcript.thread_id "
        "AND th.summary LIKE ?), 0)) = 1"
    )

    # Asked for one side, a thread is listed either with the rest or under
    # Archived, never both. Every row of a turn points at the same thread, so MAX(thread_id) names
    # it; the archived set is worked out once per query, like the cancelled
    # turns above. A legacy NULL-turn_id singleton has no thread and is never
    # archived.
    _ARCHIVED_HAVING: ClassVar[str] = (
        "COALESCE(MAX(thread_id) IN (SELECT id FROM threads WHERE archived = 1), 0) = ?"
    )

    # A thread is filed under one project at most, so ``project_id = ?`` names
    # one group and ``project_id IS NOT NULL`` names every thread filed at all —
    # which makes the Uncategorised group its exact complement. A turn with no
    # thread of its own (a legacy NULL-turn_id singleton, whose thread was never
    # written) is filed nowhere, so it belongs to Uncategorised: the COALESCE
    # reads its NULL membership as 0, which is what the unfiled test wants and
    # what the project test does not.
    _PROJECT_HAVING: ClassVar[str] = (
        "COALESCE(MAX(thread_id) IN (SELECT id FROM threads WHERE project_id = ?), 0) = 1"
    )
    _UNFILED_HAVING: ClassVar[str] = (
        "COALESCE(MAX(thread_id) IN (SELECT id FROM threads WHERE project_id IS NOT NULL), 0) = 0"
    )

    @classmethod
    def _thread_query_filter(cls, query: str, *, archived: bool | None = None,
                             project: int | str | None = None,
                             ) -> tuple[str, tuple[str | int, ...]]:
        """The feed's HAVING clause over a per-turn GROUP: always drops a
        cancelled reply-less orphan (``_CANCELLED_ORPHAN_HAVING``), keeps only
        the archived threads when ``archived`` is True and only the rest when
        it is False (``_ARCHIVED_HAVING``; None keeps both), keeps only one
        project's threads when ``project`` is an id and only the unfiled ones
        when it is :attr:`UNCATEGORISED` (``_PROJECT_HAVING`` /
        ``_UNFILED_HAVING``; None keeps every group), and when ``query`` is non-empty additionally
        keeps only threads carrying a user-role row OR a thread label matching
        it (case-insensitive substring). Shared by ``recent_threads`` (the
        page) and ``count_turns`` (its ``has_more``) so search and feed run one
        identical path."""
        conditions = [cls._CANCELLED_ORPHAN_HAVING]
        params: list[str | int] = []
        if archived is not None:
            conditions.append(cls._ARCHIVED_HAVING)
            params.append(int(archived))
        if project is not None:
            if isinstance(project, str):
                conditions.append(cls._UNFILED_HAVING)
            else:
                conditions.append(cls._PROJECT_HAVING)
                params.append(project)
        query = (query or "").strip()
        if query:
            term = f"%{query}%"
            conditions.append(
                "(MAX(CASE WHEN role = 'user' AND content LIKE ? THEN 1 ELSE 0 END) = 1"
                f" OR {cls._GIST_MATCH})",
            )
            params.extend([term, term])
        return " HAVING " + " AND ".join(conditions), tuple(params)

    @classmethod
    def _placeholders(cls, count: int) -> str:
        """A comma-joined ``?`` list of length ``count`` for an ``IN (...)`` clause."""
        return ",".join("?" * count)
