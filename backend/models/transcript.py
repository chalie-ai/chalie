from __future__ import annotations

from datetime import datetime, timedelta, timezone
from typing import ClassVar, Self, cast

from configs.enums.channels import DELEGATE_CHANNEL_SPAN
from models.model import Model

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

    _SETTLE_PREDICATE: ClassVar[str] = "role = 'assistant' AND settled = 1"

    _TURN_KEY: ClassVar[str] = "COALESCE(turn_id, -id)"

    _PREVIEW_CHARS: ClassVar[int] = 200

    UNCATEGORISED: ClassVar[str] = "none"

    @classmethod
    def next_turn_id(cls, turn_id: int | None, channel: str) -> int:
        row = cls._bound_connection().execute(
            "SELECT COALESCE(?, (SELECT COALESCE(MAX(turn_id), 0) + 1 "
            "FROM transcript WHERE channel = ?))",
            (turn_id, channel),
        ).fetchone()
        return int(row[0])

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
    def ids_for_turn(cls, channel: str, turn_id: int) -> list[int]:
        rows = cls._bound_connection().execute(
            "SELECT id FROM transcript WHERE channel = ? AND turn_id = ? ORDER BY id",
            (channel, turn_id),
        ).fetchall()
        return [int(r[0]) for r in rows]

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

    def set_deliberation_score(self, score: float) -> Self:
        self.deliberation_score = score
        return self.save()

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

    @classmethod
    def count_turns(cls, channel: str, *, exclude_roles: tuple[str, ...] = (),
                    query: str = "", archived: bool | None = None,
                    project: int | str | None = None) -> int:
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
    def turn_scope_ids(cls, ids: list[int]) -> list[int]:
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

    _CANCELLED_ORPHAN_HAVING: ClassVar[str] = (
        "NOT (MAX(CASE WHEN role != 'user' OR joined = 1 THEN 1 ELSE 0 END) = 0 "
        "AND MAX(COALESCE((channel, turn_id) IN (SELECT te.channel, te.turn_id "
        "FROM turn_executions te WHERE te.state = 'cancelled' AND te.id IN "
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
