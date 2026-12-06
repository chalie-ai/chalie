from __future__ import annotations

import logging
import sqlite3
from datetime import timedelta
from pathlib import Path
from typing import TYPE_CHECKING

from models.machine_state import MachineStateRow
from models.memory import MemoryRow
from models.turn_execution import TurnExecution
from services.app_version import get_version
from services.file_mapper_service import FileMapperService
from services.locale_service import to_local
from services.time_utils import PARSE_SENTINEL, parse_utc, utc_now
from services.versioned_database_service import VersionedDatabaseService

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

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


def _day(value: str, record_id: str, field: str) -> str:
    if not value.strip():
        logger.error("%s record %s carries no %s", _LOG, record_id, field)
        return _NO_DATE
    parsed = parse_utc(value)
    if parsed == PARSE_SENTINEL:
        logger.error("%s record %s has an unreadable %s: %r", _LOG, record_id, field, value)
        return _NO_DATE
    return to_local(parsed).strftime("%Y-%m-%d")


def render_fact(
    record_id: str,
    subject: str,
    contents: str,
    created_at: str,
    last_updated_at: str,
) -> str:
    created = _day(created_at, record_id, "created_at")
    updated = _day(last_updated_at, record_id, "last_updated_at")
    return f"fact {record_id} ({created}, updated {updated}) {subject}: {contents}"


def render_episode(record_id: str, contents: str, cues: str, created_at: str) -> str:
    episode = f"episode {record_id} ({_day(created_at, record_id, 'created_at')}) {contents}"
    if cues.strip():
        return f"{episode}\ncues: {cues}"
    return episode


class MemoryConversionService:
    """First-boot conversion driver: old records in, memories out, in batches."""

    def __init__(self) -> None:
        self._done = False

    def due(self) -> bool:
        if self._done:
            return False
        done = MachineStateRow.newest_active_by_key(_DONE_KEY)
        if done is not None and done.value:
            self._done = True
            return False
        return not self._crash_backoff_active()

    def tick(self) -> str:
        done = MachineStateRow.newest_active_by_key(_DONE_KEY)
        if done is not None and done.value:
            self._done = True
            return "already converted"

        converted = self._converted()
        pinned = MachineStateRow.newest_active_by_key(_SOURCE_KEY)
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
            try:
                found = VersionedDatabaseService().previous_database(
                    FileMapperService.get_data_path(), get_version()
                )
            except (FileNotFoundError, ValueError) as exc:
                logger.error("%s cannot tell which version is running: %s", _LOG, exc)
                return self._back_off("version unreadable")
            if found is None:
                return self._mark_done("no previous database")
            source = found
            MachineStateRow.store(key=_SOURCE_KEY, value=source.name, source=_SOURCE)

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
            written = MemoryRow.count()
            mp = self._run_turn("\n".join(batch))
            execution = mp.turn_execution_service.latest_for_turn()
            state = execution.state if execution is not None else "no execution row"
            crash = mp.crash_exception
            if state != TurnExecution.COMPLETED or crash is not None:
                detail = "" if crash is None else f": {type(crash).__name__}: {crash}"
                logger.error(
                    "%s records %d-%d of %s did not convert (turn state %s%s) — "
                    "the offset stays at record %d",
                    _LOG,
                    first,
                    last,
                    source.name,
                    state,
                    detail,
                    converted,
                )
                return self._back_off(f"crashed at records {first}-{last} of {total}")
            if MemoryRow.count() <= written:
                logger.warning(
                    "%s records %d-%d of %s completed a turn that wrote no memory",
                    _LOG,
                    first,
                    last,
                    source.name,
                )
            converted = last
            MachineStateRow.store(key=_CONVERTED_KEY, value=str(converted), source=_SOURCE)
            batches += 1

        return self._mark_done(f"converted={total} batches={batches}")

    def _back_off(self, status: str) -> str:
        MachineStateRow.store(key=_CRASHED_AT_KEY, value=utc_now().isoformat(), source=_SOURCE)
        return status

    def _mark_done(self, status: str) -> str:
        MachineStateRow.store(key=_DONE_KEY, value=utc_now().isoformat(), source=_SOURCE)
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
                    records.append(render_fact(rid, subject, contents, created, updated))
            if _has_table(conn, "memory_map"):
                for rid, contents, cues, created in _rows(conn, _MAP_SQL):
                    records.append(render_episode(rid, contents, cues, created))
            return records
        except sqlite3.Error as exc:
            logger.error("%s cannot read the records of %s: %s", _LOG, path, exc)
            return "source unreadable"
        finally:
            conn.close()

    def _run_turn(self, batch: str) -> "MessageProcessor":
        from configs.channels.memory_conversion import MemoryConversionConfig
        from controllers.message_processor import MessageProcessor

        turn_id = self._load_turn_id()
        mp = MessageProcessor.process(
            MemoryConversionConfig(),
            batch,
            turn_id=turn_id if turn_id is not None else -1,
        )
        mp.result()
        if turn_id is None:
            MachineStateRow.store(
                key=_TURN_ID_KEY,
                value=str(mp.turn_id),
                source=_SOURCE,
            )
        return mp

    def _load_turn_id(self) -> int | None:
        row = MachineStateRow.newest_active_by_key(_TURN_ID_KEY)
        if not row or not row.value:
            return None
        try:
            return int(row.value)
        except (TypeError, ValueError):
            logger.error(
                "%s turn_id %r is not a number — starting a fresh thread",
                _LOG,
                row.value,
            )
            return None

    def _converted(self) -> int:
        row = MachineStateRow.newest_active_by_key(_CONVERTED_KEY)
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
        row = MachineStateRow.newest_active_by_key(_CRASHED_AT_KEY)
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
