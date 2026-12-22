from __future__ import annotations

import logging
import sqlite3
from datetime import timedelta
from pathlib import Path

from configs.channels.memory_conversion import MemoryConversionConfig
from models.machine_state import MachineStateRow
from models.memory import MemoryRow
from services.app_version import get_version
from services.background_turn import BackgroundThread
from services.file_mapper_service import FileMapperService
from services.locale_service import to_local
from services.time_utils import PARSE_SENTINEL, parse_utc, utc_now
from services.versioned_database_service import VersionedDatabaseService

_LOG = "[MEMORY CONVERSION]"

_BATCH_SIZE = 20

_CRASH_BACKOFF = timedelta(hours=1)

_SOURCE = "memory_conversion_job"

_NO_DATE = "(no date)"

_TURN_ID_KEY = "memory_conversion:turn_id"
_CONVERTED_KEY = "memory_conversion:converted"
_DONE_KEY = "memory_conversion:done"
_CRASHED_AT_KEY = "memory_conversion:crashed_at"
_SOURCE_KEY = "memory_conversion:source"

_GRAPH_SQL = (
    "SELECT id, subject, contents, created_at, last_updated_at "
    "FROM memory_graph ORDER BY id"
)
_MAP_SQL = "SELECT id, contents, cues, created_at FROM memory_map ORDER BY id"

logger = logging.getLogger(__name__)


def _text(value: object) -> str:
    return "" if value is None else str(value)


def _rows(conn: sqlite3.Connection, sql: str) -> list[tuple[str, ...]]:
    return [tuple(_text(value) for value in row) for row in conn.execute(sql).fetchall()]


def _has_table(conn: sqlite3.Connection, name: str) -> bool:
    row = conn.execute(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?", (name,)
    ).fetchone()
    return row is not None


def _day(value: str, record_id: str, field: str, user_id: int) -> str:
    if not value.strip():
        logger.error("%s record %s carries no %s", _LOG, record_id, field)
        return _NO_DATE
    parsed = parse_utc(value)
    if parsed == PARSE_SENTINEL:
        logger.error("%s record %s has an unreadable %s: %r", _LOG, record_id, field, value)
        return _NO_DATE
    return to_local(parsed, user_id).strftime("%Y-%m-%d")


def render_fact(
    record_id: str,
    subject: str,
    contents: str,
    created_at: str,
    last_updated_at: str,
    user_id: int,
) -> str:
    created = _day(created_at, record_id, "created_at", user_id)
    updated = _day(last_updated_at, record_id, "last_updated_at", user_id)
    return f"fact {record_id} ({created}, updated {updated}) {subject}: {contents}"


def render_episode(record_id: str, contents: str, cues: str, created_at: str, user_id: int) -> str:
    episode = f"episode {record_id} ({_day(created_at, record_id, 'created_at', user_id)}) {contents}"
    if cues.strip():
        return f"{episode}\ncues: {cues}"
    return episode


class MemoryConversionService:
    """First-boot conversion driver: old records in, memories out, in batches."""

    def __init__(self, user_id: int) -> None:
        self._user_id = user_id
        self._config = MemoryConversionConfig(user_id)
        self._thread = BackgroundThread(lambda: self._config, _LOG, _SOURCE, _TURN_ID_KEY)
        self._done = False
        self._pin_checked = False

    def pin_source(self) -> None:
        if self._pin_checked:
            return
        done = MachineStateRow.newest_active_by_key(self._user_id, _DONE_KEY)
        pinned = MachineStateRow.newest_active_by_key(self._user_id, _SOURCE_KEY)
        if not (done is not None and done.value) and not (pinned is not None and pinned.value):
            self._pin()
        self._pin_checked = True

    def due(self) -> bool:
        if self._done:
            return False
        done = MachineStateRow.newest_active_by_key(self._user_id, _DONE_KEY)
        if done is not None and done.value:
            self._done = True
            return False
        return not self._crash_backoff_active()

    def tick(self) -> str:
        done = MachineStateRow.newest_active_by_key(self._user_id, _DONE_KEY)
        if done is not None and done.value:
            self._done = True
            return "already converted"

        converted = self._converted()
        pinned = MachineStateRow.newest_active_by_key(self._user_id, _SOURCE_KEY)
        name = pinned.value if pinned is not None else None
        if name:
            source = FileMapperService.get_data_path() / name
            if not source.exists():
                logger.error(
                    "%s pinned source %s no longer exists at offset %d — nothing left to read",
                    _LOG,
                    name,
                    converted,
                )
                return self._mark_done(f"{name} is gone at offset {converted}")
        else:
            found = self._pin()
            if isinstance(found, str):
                return self._back_off(found)
            if found is None:
                return self._mark_done("no previous database")
            source = found

        records = self._read_records(source)
        if isinstance(records, str):
            return self._back_off(records)
        total = len(records)
        if total == 0:
            return self._mark_done(f"{source.name} holds no records")
        if converted >= total:
            return self._mark_done(f"offset {converted} passes {total} records")

        batches = 0
        while converted < total:
            batch = records[converted:converted + _BATCH_SIZE]
            first, last = converted + 1, converted + len(batch)
            written = MemoryRow.count(self._user_id)
            mp = self._thread.run("\n".join(batch))
            if not self._thread.completed(mp, f"records {first}-{last} of {source.name}"):
                logger.error(
                    "%s records %d-%d of %s did not convert — the offset stays at record %d",
                    _LOG,
                    first,
                    last,
                    source.name,
                    converted,
                )
                return self._back_off(f"crashed at records {first}-{last} of {total}")
            if MemoryRow.count(self._user_id) <= written:
                logger.warning(
                    "%s records %d-%d of %s completed a turn that wrote no memory",
                    _LOG,
                    first,
                    last,
                    source.name,
                )
            converted = last
            MachineStateRow.store(self._user_id, key=_CONVERTED_KEY, value=str(converted), source=_SOURCE)
            batches += 1

        return self._mark_done(f"converted={total} batches={batches}")

    def _pin(self) -> Path | str | None:
        try:
            found = VersionedDatabaseService().previous_database(
                FileMapperService.get_data_path(), get_version()
            )
        except (FileNotFoundError, ValueError) as exc:
            logger.error("%s cannot tell which version is running: %s", _LOG, exc)
            return "version unreadable"
        if found is not None:
            MachineStateRow.store(self._user_id, key=_SOURCE_KEY, value=found.name, source=_SOURCE)
        return found

    def _back_off(self, status: str) -> str:
        MachineStateRow.store(self._user_id, key=_CRASHED_AT_KEY, value=utc_now().isoformat(), source=_SOURCE)
        return status

    def _mark_done(self, status: str) -> str:
        MachineStateRow.store(self._user_id, key=_DONE_KEY, value=utc_now().isoformat(), source=_SOURCE)
        self._done = True
        return status

    def _read_records(self, path: Path) -> "list[str] | str":
        try:
            conn = sqlite3.connect(f"file:{path}?mode=ro", uri=True)
        except sqlite3.Error as exc:
            logger.error("%s cannot open %s read-only: %s", _LOG, path, exc)
            return "source unreadable"

        try:
            records: list[str] = []
            if _has_table(conn, "memory_graph"):
                for rid, subject, contents, created, updated in _rows(conn, _GRAPH_SQL):
                    records.append(render_fact(rid, subject, contents, created, updated, self._user_id))
            if _has_table(conn, "memory_map"):
                for rid, contents, cues, created in _rows(conn, _MAP_SQL):
                    records.append(render_episode(rid, contents, cues, created, self._user_id))
            return records
        except sqlite3.Error as exc:
            logger.error("%s cannot read the records of %s: %s", _LOG, path, exc)
            return "source unreadable"
        finally:
            conn.close()

    def _converted(self) -> int:
        row = MachineStateRow.newest_active_by_key(self._user_id, _CONVERTED_KEY)
        value = row.value if row is not None else None
        if value is None or not value:
            return 0
        try:
            converted = int(value)
        except ValueError:
            logger.error("%s offset %r is not a number — restarting at record 1", _LOG, value)
            return 0
        if converted < 0:
            logger.error("%s offset %d is negative — restarting at record 1", _LOG, converted)
            return 0
        return converted

    def _crash_backoff_active(self) -> bool:
        row = MachineStateRow.newest_active_by_key(self._user_id, _CRASHED_AT_KEY)
        value = row.value if row is not None else None
        if value is None or not value:
            return False
        crashed_at = parse_utc(value)
        if crashed_at == PARSE_SENTINEL:
            logger.error(
                "%s crash time %r is unreadable — treating the back-off as expired",
                _LOG,
                value,
            )
            return False
        return utc_now() - crashed_at < _CRASH_BACKOFF
