from __future__ import annotations

from collections.abc import Sequence
from datetime import datetime, timedelta, timezone
from typing import ClassVar, Self, cast

from configs.enums.channels import DELEGATE_CHANNEL_SPAN, delegate_type
from models.model import Model
from models.plan_task import PLAN_NUDGE
from models.setting import Setting

_CHILD_ROW_LAG = timedelta(minutes=1)


def _row_time(stamp: str, shift: timedelta = timedelta()) -> str:
    at = datetime.fromisoformat(stamp)
    if at.tzinfo is not None:
        at = at.astimezone(timezone.utc)
    return (at + shift).strftime("%Y-%m-%d %H:%M:%S")


class Transcript(Model):
    """One ``transcript`` row: the persistent conversation record."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id", "channel", "role", "content", "tool_call_id", "tool_name",
        "internal", "created_at", "xml_migrated",
        "turn_id", "settled", "joined", "thread_id", "copied",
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
    created_at: str
    xml_migrated: int
    turn_id: int | None
    settled: int
    joined: int
    thread_id: int | None
    copied: int

    _SETTLE_PREDICATE: ClassVar[str] = "role = 'assistant' AND settled = 1"

    _TURN_KEY: ClassVar[str] = "COALESCE(turn_id, -id)"

    _TURN_START: ClassVar[str] = "(role = 'user' OR tool_call_id IS NOT NULL) AND joined = 0"

    _VISIBLE: ClassVar[str] = "internal = 0 AND copied = 0 AND NOT (joined = 1 AND content = ?)"

    _USER_MESSAGE: ClassVar[str] = "role = 'user' AND tool_call_id IS NULL"

    _PREVIEW_CHARS: ClassVar[int] = 200

    UNCATEGORISED: ClassVar[str] = "none"

    TURN_WATERMARK: ClassVar[str] = "thread_turn_watermark"

    @classmethod
    def next_turn_id(cls, turn_id: int | None, channel: str) -> int:
        if turn_id is not None:
            return turn_id
        row = cls._bound_connection().execute(
            "SELECT COALESCE(MAX(turn_id), 0) + 1 FROM transcript WHERE channel = ?",
            (channel,),
        ).fetchone()
        return max(int(row[0]), cls.turn_watermark(channel) + 1)

    @classmethod
    def turn_watermark(cls, channel: str) -> int:
        raw = Setting.get_value(f"{cls.TURN_WATERMARK}:{channel}")
        return int(raw) if raw is not None and raw.isdigit() else 0

    @classmethod
    def retire_turn_id(cls, channel: str, turn_id: int) -> None:
        if turn_id <= cls.turn_watermark(channel):
            return
        Setting.set(
            f"{cls.TURN_WATERMARK}:{channel}", str(turn_id), "int",
            "Highest thread number this channel has ever used, so a deleted thread's number is never handed out again",
        )

    @classmethod
    def settle0(cls, channel: str, turn_id: int) -> int | None:
        row = cls._bound_connection().execute(
            f"SELECT MIN(id) FROM transcript WHERE channel = ? AND turn_id = ? "
            f"AND {cls._SETTLE_PREDICATE}",
            (channel, turn_id),
        ).fetchone()
        return int(row[0]) if row and row[0] is not None else None

    @classmethod
    def first_id(cls, channel: str, turn_id: int, *, above: int = 0) -> int | None:
        row = cls._bound_connection().execute(
            "SELECT MIN(id) FROM transcript WHERE channel = ? AND turn_id = ? AND id > ?",
            (channel, turn_id, above),
        ).fetchone()
        return int(row[0]) if row and row[0] is not None else None

    @classmethod
    def last_id(cls, channel: str, turn_id: int) -> int | None:
        row = cls._bound_connection().execute(
            "SELECT MAX(id) FROM transcript WHERE channel = ? AND turn_id = ?",
            (channel, turn_id),
        ).fetchone()
        return int(row[0]) if row and row[0] is not None else None

    @classmethod
    def last_answer_id(cls, channel: str, turn_id: int) -> int | None:
        row = cls._bound_connection().execute(
            f"SELECT MAX(id) FROM transcript WHERE channel = ? AND turn_id = ? "
            f"AND {cls._SETTLE_PREDICATE}",
            (channel, turn_id),
        ).fetchone()
        return int(row[0]) if row and row[0] is not None else None

    @classmethod
    def project_summary_rows(cls, project_id: int, above: int) -> list[Transcript]:
        rows = cls._bound_connection().execute(
            "SELECT transcript.* FROM transcript "
            "JOIN threads ON threads.channel = transcript.channel "
            "AND threads.turn_id = transcript.turn_id "
            "WHERE threads.project_id = ? AND transcript.id > ? "
            f"AND {cls._VISIBLE} "
            f"AND ({cls._USER_MESSAGE} OR {cls._SETTLE_PREDICATE}) "
            "ORDER BY transcript.id",
            (project_id, above, PLAN_NUDGE),
        ).fetchall()
        return [cls.hydrate(row) for row in rows]

    @classmethod
    def goal_inputs(cls, channel: str, turn_id: int, role: str, transcript_id: int | None) -> list[Transcript]:
        rows = cls._bound_connection().execute(
            "WITH filtered AS ("
            "SELECT transcript.* FROM transcript "
            f"WHERE channel = ? AND turn_id = ? AND {cls._VISIBLE} "
            "AND role = ? AND (tool_call_id IS NULL OR ?)"
            ") "
            "SELECT filtered.* FROM filtered "
            "WHERE filtered.id >= COALESCE((SELECT MAX(id) FROM filtered WHERE id < ?), 0) "
            "ORDER BY filtered.id",
            (channel, turn_id, PLAN_NUDGE, role, delegate_type(channel) is not None, transcript_id),
        ).fetchall()
        return [cls.hydrate(row) for row in rows]

    @classmethod
    def ids_for_turn(cls, channel: str, turn_id: int) -> list[int]:
        rows = cls._bound_connection().execute(
            "SELECT id FROM transcript WHERE channel = ? AND turn_id = ? ORDER BY id",
            (channel, turn_id),
        ).fetchall()
        return [int(r[0]) for r in rows]

    _COPY_EXCLUDED: ClassVar[tuple[str, ...]] = ("id", "turn_id", "thread_id", "copied")

    @classmethod
    def copy_turn(
        cls,
        channel: str,
        turn_id: int,
        into_turn_id: int,
        thread_id: int,
        through_id: int | None = None,
    ) -> int:
        columns = ", ".join(name for name in cls.__columns__ if name not in cls._COPY_EXCLUDED)
        table = cls.get_table()
        conn = cls._bound_connection()
        cutoff = " AND id <= ?" if through_id is not None else ""
        scope: tuple[object, ...] = (
            (channel, turn_id, through_id) if through_id is not None else (channel, turn_id)
        )
        newest = conn.execute(
            f"SELECT CAST((julianday('now') - MAX(julianday(created_at))) * 86400 AS INTEGER) "
            f"FROM {table} WHERE channel = ? AND turn_id = ?{cutoff}",
            scope,
        ).fetchone()
        inserted = conn.execute(
            f"INSERT INTO {table} ({columns}, turn_id, thread_id, copied) "
            f"SELECT {columns}, ?, ?, 1 FROM {table} WHERE channel = ? AND turn_id = ?{cutoff} ORDER BY id",
            (into_turn_id, thread_id, *scope),
        )
        conn.execute(
            f"UPDATE {table} SET created_at = datetime(created_at, ?) WHERE channel = ? AND turn_id = ?",
            (f"{int(newest[0] or 0)} seconds", channel, into_turn_id),
        )
        return inserted.rowcount

    @classmethod
    def joined_since(cls, channel: str, turn_id: int, after_id: int) -> list[Self]:
        return (
            cls.filter("channel", channel)
            .filter("turn_id", turn_id)
            .filter("joined", 1)
            .filter("id", after_id, ">")
            .order_by("id ASC")
            .get()
        )

    @classmethod
    def last_user_message_at(cls) -> str | None:
        row = cls._bound_connection().execute(
            "SELECT MAX(created_at) FROM transcript WHERE role = 'user'",
        ).fetchone()
        return cast("str | None", row[0]) if row else None

    @classmethod
    def distinct_channels(cls) -> list[str]:
        rows = cls._bound_connection().execute(
            "SELECT DISTINCT channel FROM transcript ORDER BY channel",
        ).fetchall()
        return [cast("str", r[0]) for r in rows]

    _OWNER_FILTER: ClassVar[str] = " AND thread_id IN (SELECT id FROM threads WHERE user_id = ?)"

    @classmethod
    def newest_of_role(cls, role: str, user_id: int) -> Self | None:
        row = cls._bound_connection().execute(
            f"SELECT * FROM {cls.get_table()} WHERE role = ?{cls._OWNER_FILTER} ORDER BY id DESC LIMIT 1",
            (role, user_id),
        ).fetchone()
        return cls.hydrate(row) if row is not None else None

    @classmethod
    def owned(cls, transcript_id: int, user_id: int) -> bool:
        row = cls._bound_connection().execute(
            f"SELECT 1 FROM {cls.get_table()} t JOIN threads th ON t.thread_id = th.id "
            "WHERE t.id = ? AND th.user_id = ?",
            (transcript_id, user_id),
        ).fetchone()
        return row is not None

    @classmethod
    def oldest_in_channel(cls, channel: str, user_id: int) -> Self | None:
        row = cls._bound_connection().execute(
            f"SELECT * FROM {cls.get_table()} WHERE channel = ?{cls._OWNER_FILTER} "
            "ORDER BY created_at ASC, id ASC LIMIT 1",
            (channel, user_id),
        ).fetchone()
        return cls.hydrate(row) if row is not None else None

    @classmethod
    def in_window(cls, channels: Sequence[str], lo: str, hi: str, user_id: int) -> list[dict[str, object]]:
        rows = cls._bound_connection().execute(
            f"SELECT channel, role, content, created_at FROM {cls.get_table()} "
            f"WHERE channel IN ({cls._placeholders(len(channels))}) "
            f"AND created_at >= ? AND created_at <= ?{cls._OWNER_FILTER} "
            "ORDER BY created_at ASC, id ASC",
            (*channels, lo, hi, user_id),
        ).fetchall()
        return [dict(row) for row in rows]

    @classmethod
    def count_turns(cls, channel: str, *, user_id: int,
                    exclude_roles: tuple[str, ...] = (),
                    query: str = "", archived: bool | None = None,
                    project: int | str | None = None) -> int:
        role_filter = "".join(" AND role != ?" for _ in exclude_roles)
        having, having_params = cls._thread_query_filter(query, archived=archived, project=project)
        row = cls._bound_connection().execute(
            f"SELECT COUNT(*) FROM (SELECT 1 FROM transcript "
            f"WHERE channel = ?{cls._OWNER_FILTER}{role_filter} GROUP BY {cls._TURN_KEY}{having})",
            (channel, user_id, *exclude_roles, *having_params),
        ).fetchone()
        return int(row[0]) if row and row[0] is not None else 0

    @classmethod
    def recent_threads(cls, channel: str, *, user_id: int,
                       exclude_roles: tuple[str, ...] = (),
                       limit: int = 20, offset: int = 0, query: str = "",
                       archived: bool | None = None,
                       project: int | str | None = None,
                       ) -> list[dict[str, object]]:
        role_filter = "".join(" AND role != ?" for _ in exclude_roles)
        having, having_params = cls._thread_query_filter(query, archived=archived, project=project)
        conn = cls._bound_connection()
        page_keys = [
            int(r[0]) for r in conn.execute(
                f"SELECT {cls._TURN_KEY} AS k FROM transcript "
                f"WHERE channel = ?{cls._OWNER_FILTER}{role_filter} "
                f"GROUP BY k{having} ORDER BY MAX(id) DESC LIMIT ? OFFSET ?",
                (channel, user_id, *exclude_roles, *having_params, limit, offset),
            ).fetchall()
        ]
        if not page_keys:
            return []

        placeholders = cls._placeholders(len(page_keys))
        meta_rows = conn.execute(
            f"SELECT {cls._TURN_KEY} AS k, MAX(id) AS last_id, MAX(created_at) AS last_ts, "
            f"COUNT(*) AS cnt "
            f"FROM transcript "
            f"WHERE channel = ?{cls._OWNER_FILTER}{role_filter} AND {cls._TURN_KEY} IN ({placeholders}) "
            f"GROUP BY k",
            (channel, user_id, *exclude_roles, *page_keys),
        ).fetchall()
        first_rows = conn.execute(
            f"SELECT {cls._TURN_KEY} AS k, content FROM transcript "
            f"WHERE channel = ?{cls._OWNER_FILTER}{role_filter} AND {cls._TURN_KEY} IN ({placeholders}) "
            f"GROUP BY k ORDER BY MIN(id) ASC",
            (channel, user_id, *exclude_roles, *page_keys),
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
        return [
            row.to_dict()
            for row in cls.filter("channel", channel)
            .filter("turn_id", turn_id)
            .order_by("id ASC")
            .get()
        ]

    @classmethod
    def opening_row(cls, channel: str, turn_id: int) -> dict[str, object] | None:
        return next(
            (row for row in cls.by_turn(channel, turn_id) if row.get("role") != "assistant"),
            None,
        )

    @classmethod
    def delegate_turns(
        cls, calls: dict[int, tuple[str, str | None]],
    ) -> dict[int, dict[str, object]]:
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
        return {int(r[0]): {"channel": r[1], "thread_id": r[2]} for r in rows}

    @classmethod
    def turn_starts(cls, channel: str, thread_id: int, limit: int | None,
                    before: int | None) -> tuple[list[int], bool]:
        conn = cls._bound_connection()
        bound = "" if before is None else " AND id < ?"
        sql = (
            f"SELECT id FROM transcript WHERE channel = ? AND turn_id = ? AND {cls._TURN_START}{bound} "
            f"UNION SELECT MIN(id) FROM transcript WHERE channel = ? AND turn_id = ?{bound} "
            "ORDER BY id DESC LIMIT ?"
        )
        branch: list[str | int] = [channel, thread_id, *([] if before is None else [before])]
        params = [*branch, *branch, -1 if limit is None else limit + 1]
        ids = [int(r[0]) for r in conn.execute(sql, params).fetchall() if r[0] is not None]
        has_more = limit is not None and len(ids) > limit
        return list(reversed(ids[:limit])), has_more

    @classmethod
    def turn_rows(cls, turn_id: int) -> list[dict[str, object]]:
        head = cls.get(turn_id)
        if head is None or head.turn_id is None:
            return []
        channel, thread_id = head.channel, head.turn_id
        nxt = cls._bound_connection().execute(
            "SELECT MIN(id) FROM transcript WHERE channel = ? AND turn_id = ? AND id > ? "
            f"AND {cls._TURN_START}",
            (channel, thread_id, turn_id),
        ).fetchone()
        query = (
            cls.filter("channel", channel).filter("turn_id", thread_id).filter("id", turn_id, ">=")
        )
        if nxt is not None and nxt[0] is not None:
            query = query.filter("id", int(nxt[0]), "<")
        return [row.to_dict() for row in query.order_by("id ASC").get()]

    @classmethod
    def thread_span(
        cls, channel: str, thread_id: int, below: int | None = None,
    ) -> tuple[str, str, str, int] | None:
        scope = "channel = ? AND turn_id = ?" + ("" if below is None else " AND id < ?")
        row = cls._bound_connection().execute(
            f"SELECT (SELECT content FROM transcript WHERE {scope} ORDER BY id LIMIT 1), "
            f"(SELECT created_at FROM transcript WHERE {scope} ORDER BY id LIMIT 1), "
            f"(SELECT created_at FROM transcript WHERE {scope} ORDER BY id DESC LIMIT 1), "
            f"(SELECT MAX(id) FROM transcript WHERE {scope})",
            (channel, thread_id, *([] if below is None else [below])) * 4,
        ).fetchone()
        if row is None or row[1] is None or row[2] is None:
            return None
        return cast("str", row[0] or ""), cast("str", row[1]), cast("str", row[2]), int(row[3])

    _CANCELLED_ORPHAN_HAVING: ClassVar[str] = (
        "NOT (MAX(CASE WHEN role != 'user' OR joined = 1 THEN 1 ELSE 0 END) = 0 "
        "AND MAX(COALESCE((channel, turn_id) IN (SELECT te.channel, te.turn_id "
        "FROM turn_executions te WHERE te.state = 'cancelled' "
        "AND (te.channel, te.turn_id) NOT IN (SELECT channel, thread_id FROM message_queue) AND te.id IN "
        "(SELECT MAX(id) FROM turn_executions GROUP BY channel, turn_id)), 0)) = 1)"
    )

    _GIST_MATCH: ClassVar[str] = (
        "MAX(COALESCE((SELECT 1 FROM threads th WHERE th.id = transcript.thread_id "
        "AND th.summary LIKE ?), 0)) = 1"
    )

    _ARCHIVED_HAVING: ClassVar[str] = (
        "COALESCE(MAX(thread_id) IN (SELECT id FROM threads WHERE archived = 1), 0) = ?"
    )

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
        return ",".join("?" * count)
