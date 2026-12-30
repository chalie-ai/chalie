from __future__ import annotations

import json
import logging
import re
import sqlite3
from pathlib import Path

from contracts.constants.auth import MASTER_USER_ID
from models.user import User
from services.locale_service import is_timezone_name
from services.app_version import get_version, version_sort_key
from services.file_mapper_service import FileMapperService
from services.time_utils import utc_now

logger = logging.getLogger(__name__)

_LOG = "[VersionedDB]"

_SQLITE_SIDECAR_SUFFIXES = ("-wal", "-shm")

_RETAINED_DATABASE_FILES = 3

_LINEAGE_TABLE = "database_lineage"
_FAILED_TABLES_SEPARATOR = ","

_ASIDE_INFIX = ".incomplete-"
_ASIDE_TIMESTAMP_FORMAT = "%Y%m%dT%H%M%S.%fZ"

_VIRTUAL_MODULE_RE = re.compile(r"\bUSING\s+(\w+)", re.IGNORECASE)
_FTS5_MODULE = "fts5"
_VEC0_MODULE = "vec0"

_PROVIDERS_TABLE = "providers"
_PROVIDERS_ACTIVE_COLUMN = "is_active"
_MINIMAX_PLATFORM = "minimax"
_MINIMAX_HOST_REPOINT = (
    f"UPDATE main.{_PROVIDERS_TABLE} SET host = "
    "substr(rtrim(host, '/'), 1, length(rtrim(host, '/')) - 3) || '/anthropic' "
    f"WHERE platform = '{_MINIMAX_PLATFORM}' AND rtrim(host, '/') LIKE '%/v1'"
)

_SOURCE_SCHEMA = "src"

_TURN_AXIS_BACKFILLS: dict[str, tuple[str, str]] = {
    "compactions": (
        "for_turn_id",
        "INSERT INTO main.compactions "
        "(rowid, id, channel, opening_id, compacted_up_to_id, content, created_at) "
        "SELECT c.rowid, c.id, c.channel, "
        "CASE WHEN c.for_turn_id IS NOT NULL THEN "
        f"(SELECT MIN(t.id) FROM {_SOURCE_SCHEMA}.transcript t "
        "WHERE t.channel = c.channel AND t.turn_id = c.for_turn_id) END, "
        "CASE WHEN c.for_turn_id IS NULL THEN COALESCE("
        f"(SELECT MIN(t.id) FROM {_SOURCE_SCHEMA}.transcript t "
        "WHERE t.channel = c.channel AND t.turn_id > c.compacted_up_to "
        "AND t.role != 'memory') - 1, "
        f"(SELECT MAX(t.id) FROM {_SOURCE_SCHEMA}.transcript t "
        "WHERE t.channel = c.channel), "
        "0) "
        f"WHEN EXISTS (SELECT 1 FROM {_SOURCE_SCHEMA}.transcript t "
        "WHERE t.channel = c.channel AND t.turn_id = c.for_turn_id) "
        "THEN c.compacted_up_to END, "
        "c.content, c.created_at "
        f"FROM {_SOURCE_SCHEMA}.compactions c",
    ),
}

_THREAD_LINK_COLUMN = "thread_id"
_THREAD_BACKFILLS: tuple[tuple[str, str], ...] = (
    (
        "threads",
        "INSERT INTO main.threads (channel, turn_id) "
        "SELECT channel, turn_id FROM main.transcript WHERE turn_id IS NOT NULL "
        "GROUP BY channel, turn_id ORDER BY MIN(id)",
    ),
    (
        "transcript",
        "UPDATE main.transcript SET thread_id = (SELECT th.id FROM main.threads th "
        "WHERE th.channel = transcript.channel AND th.turn_id = transcript.turn_id) "
        "WHERE turn_id IS NOT NULL",
    ),
)

_LABEL_TABLE = "thread_gist"
_LABEL_BY_OPENING_ROW = "opening_id"
_LABEL_BACKFILLS: dict[str, str] = {
    _LABEL_BY_OPENING_ROW: (
        "UPDATE main.threads SET summary = (SELECT g.gist "
        f"FROM {_SOURCE_SCHEMA}.thread_gist g JOIN main.transcript t ON t.id = g.opening_id "
        "WHERE t.thread_id = threads.id)"
    ),
    "turn_id": (
        "UPDATE main.threads SET summary = (SELECT g.gist "
        f"FROM {_SOURCE_SCHEMA}.thread_gist g "
        "WHERE g.channel = threads.channel AND g.turn_id = threads.turn_id)"
    ),
}

_LEVEL_COLUMN = "thinking_level"
_LEVEL_BACKFILL = (
    "UPDATE main.threads SET thinking_level = COALESCE((SELECT s.thinking_level "
    f"FROM {_SOURCE_SCHEMA}.transcript s "
    "WHERE s.channel = threads.channel AND s.turn_id = threads.turn_id "
    "AND s.thinking_level IN ('auto', 'medium', 'high') ORDER BY s.id DESC LIMIT 1), "
    "thinking_level)"
)

_LEVEL_NORMALIZE = (
    "UPDATE main.threads SET thinking_level = 'medium' "
    "WHERE thinking_level NOT IN ('none', 'low', 'medium', 'high', 'max')"
)

_MASTER_TABLE = "master_account"
_USERS_TABLE = "users"
_MASTER_BACKFILL = (
    "INSERT INTO main.users (id, username, password_hash, avatar, created_at) "
    "SELECT 1, username, password_hash, ?, created_at "
    f"FROM {_SOURCE_SCHEMA}.{_MASTER_TABLE} ORDER BY id LIMIT 1"
)

_TIMEZONE_COLUMN = "timezone"
_TELEMETRY_ZONE_KEY = "timezone"
_ZONE_BACKFILL = (
    f"UPDATE main.{_USERS_TABLE} SET {_TIMEZONE_COLUMN} = ? "
    f"WHERE id = ? AND {_TIMEZONE_COLUMN} IS NULL"
)

_ACCOUNT_PROVIDERS_TABLE = "account_providers"
_ACCOUNT_PROVIDERS_BACKFILL = (
    "INSERT INTO main.account_providers (user_id, provider_id) "
    "SELECT u.id, COALESCE("
    "(SELECT p.id FROM main.providers p JOIN main.settings s "
    "ON p.id = CAST(s.value AS INTEGER) WHERE s.key = 'selected_provider_id'), "
    "(SELECT p.id FROM main.providers p ORDER BY p.id LIMIT 1)) "
    "FROM main.users u WHERE u.id != ? "
    "AND EXISTS (SELECT 1 FROM main.providers)"
)

_ROWID = "rowid"


class VersionedDatabaseService:
    """Provisions the running release's main database file."""

    def __init__(self) -> None:
        self._fm = FileMapperService

    def provision(self) -> None:
        target = self._fm.get_db_path()
        version = get_version()

        if target.exists():
            if self._is_provisioned(target, version):
                logger.info(f"{_LOG} {target.name} already provisioned for {version}")
                return
            aside = self._set_aside(target)
            logger.warning(
                f"{_LOG} {target} has no lineage row for {version} — "
                f"it was not provisioned by this build; moved to {aside} "
                "and rebuilding from the newest earlier database"
            )

        source = self.previous_database(target.parent, version)
        logger.info(
            f"{_LOG} provisioning {target.name} from "
            f"{source.name if source else 'a fresh schema (no earlier database)'}"
        )

        target.parent.mkdir(parents=True, exist_ok=True)
        conn = self._create_schema(target)
        try:
            failed = self._copy_forward(conn, source) if source else []
            self._apply_seeds(conn)
            self._write_lineage(conn, version, source, failed)
        finally:
            conn.close()

        if failed:
            logger.error(
                f"{_LOG} {target.name} provisioned with "
                f"{len(failed)} unreadable table(s): {', '.join(failed)}"
            )
        else:
            logger.info(f"{_LOG} {target.name} provisioned")

        self._prune_old_databases(target)

    def _is_provisioned(self, target: Path, version: str) -> bool:
        try:
            conn = sqlite3.connect(f"file:{target}?mode=ro", uri=True)
        except sqlite3.Error as exc:
            logger.warning(f"{_LOG} cannot open {target.name}: {exc}")
            return False
        try:
            row = conn.execute(
                f"SELECT 1 FROM {_LINEAGE_TABLE} WHERE version = ?", (version,)
            ).fetchone()
            return row is not None
        except sqlite3.Error as exc:
            logger.warning(f"{_LOG} cannot read the lineage of {target.name}: {exc}")
            return False
        finally:
            conn.close()

    def _set_aside(self, path: Path) -> Path:
        aside = path.with_name(
            f"{path.name}{_ASIDE_INFIX}{utc_now().strftime(_ASIDE_TIMESTAMP_FORMAT)}"
        )
        for suffix in _SQLITE_SIDECAR_SUFFIXES:
            sidecar = path.with_name(path.name + suffix)
            if sidecar.exists():
                sidecar.rename(aside.with_name(aside.name + suffix))
        path.rename(aside)
        return aside

    def _remove_database_file(self, path: Path) -> None:
        path.unlink()
        for suffix in _SQLITE_SIDECAR_SUFFIXES:
            path.with_name(path.name + suffix).unlink(missing_ok=True)

    def previous_database(self, data_dir: Path, version: str) -> Path | None:
        running = version_sort_key(version)
        older = [
            path
            for path, found in self._versioned_databases(data_dir)
            if version_sort_key(found) < running
        ]
        if older:
            return older[-1]
        legacy = self._legacy_database(data_dir)
        return legacy if legacy.exists() else None

    def _legacy_database(self, data_dir: Path) -> Path:
        return data_dir / self._fm.get_legacy_db_path().name

    def _versioned_databases(self, data_dir: Path) -> list[tuple[Path, str]]:
        found: list[tuple[Path, str]] = []
        for path in sorted(data_dir.glob("*")) if data_dir.is_dir() else []:
            version = self._fm.version_from_db_path(path)
            if version is None:
                continue
            try:
                version_sort_key(version)
            except ValueError:
                logger.warning(f"{_LOG} ignoring {path.name}: {version!r} is not a version")
                continue
            found.append((path, version))
        return sorted(found, key=lambda pair: version_sort_key(pair[1]))

    def _create_schema(self, target: Path) -> sqlite3.Connection:
        conn = sqlite3.connect(str(target))
        conn.isolation_level = None
        conn.enable_load_extension(True)
        import sqlite_vec
        sqlite_vec.load(conn)
        conn.execute("PRAGMA journal_mode=WAL")
        conn.executescript(self._schema_statements(seeds=False))
        return conn

    def _apply_seeds(self, conn: sqlite3.Connection) -> None:
        conn.executescript(self._schema_statements(seeds=True))

    def _schema_statements(self, seeds: bool) -> str:
        schema_sql = self._fm.get_schema_path().read_text(encoding="utf-8")
        chunks: list[str] = []
        buffer = ""
        for line in schema_sql.splitlines(keepends=True):
            buffer += line
            if sqlite3.complete_statement(buffer):
                chunks.append(buffer)
                buffer = ""
        if buffer.strip():
            chunks.append(buffer)
        return "".join(c for c in chunks if self._is_seed(c) is seeds)

    @staticmethod
    def _is_seed(chunk: str) -> bool:
        body = "\n".join(
            line for line in chunk.splitlines() if not line.strip().startswith("--")
        ).strip()
        return body.upper().startswith("INSERT")

    def _copy_forward(self, conn: sqlite3.Connection, source: Path) -> list[str]:
        conn.execute("PRAGMA foreign_keys=OFF")
        conn.execute(f"ATTACH DATABASE ? AS {_SOURCE_SCHEMA}", (str(source),))
        try:
            failed: list[str] = []
            source_tables = self._table_names(conn, _SOURCE_SCHEMA)
            for table in self._copyable_tables(conn):
                if table not in source_tables:
                    continue
                backfill = self._backfill_statement(conn, table)
                if backfill is not None:
                    self._backfill_table(conn, table, backfill, source)
                elif not self._copy_table(conn, table):
                    failed.append(table)
            self._repoint_minimax_hosts(conn)
            if "transcript" in source_tables and _THREAD_LINK_COLUMN not in self._columns(
                conn, _SOURCE_SCHEMA, "transcript"
            ):
                for table, statement in _THREAD_BACKFILLS:
                    self._backfill_table(conn, table, statement, source)
            if _LABEL_TABLE in source_tables:
                self._backfill_table(conn, _LABEL_TABLE, self._label_backfill(conn), source)
            if "transcript" in source_tables and _LEVEL_COLUMN in self._columns(
                conn, _SOURCE_SCHEMA, "transcript"
            ):
                self._backfill_table(conn, "threads", _LEVEL_BACKFILL, source)
            if "threads" in self._table_names(conn, "main"):
                self._backfill_table(conn, "threads", _LEVEL_NORMALIZE, source)
            if _MASTER_TABLE in source_tables and _USERS_TABLE in self._table_names(
                conn, "main"
            ):
                self._backfill_table(
                    conn, _USERS_TABLE, _MASTER_BACKFILL, source, (User.random_avatar(),)
                )
            if _ACCOUNT_PROVIDERS_TABLE in self._table_names(conn, "main") and (
                _ACCOUNT_PROVIDERS_TABLE not in source_tables
            ):
                self._backfill_table(
                    conn, _ACCOUNT_PROVIDERS_TABLE, _ACCOUNT_PROVIDERS_BACKFILL, source, (MASTER_USER_ID,)
                )
            if _USERS_TABLE in self._table_names(conn, "main") and (
                _USERS_TABLE not in source_tables
                or _TIMEZONE_COLUMN not in self._columns(conn, _SOURCE_SCHEMA, _USERS_TABLE)
            ):
                self._backfill_timezones(conn)
            for table, module in self._virtual_tables(conn, "main").items():
                if module == _FTS5_MODULE and not self._rebuild_index(conn, table):
                    failed.append(table)
            self._carry_sequences(conn)
            return failed
        finally:
            conn.execute(f"DETACH DATABASE {_SOURCE_SCHEMA}")

    def _repoint_minimax_hosts(self, conn: sqlite3.Connection) -> None:
        if _PROVIDERS_TABLE not in self._table_names(conn, "main"):
            return
        if _PROVIDERS_TABLE not in self._table_names(conn, _SOURCE_SCHEMA):
            return
        try:
            conn.execute(_MINIMAX_HOST_REPOINT)
        except sqlite3.Error as exc:
            logger.warning(f"{_LOG} minimax hosts left at the old address — {exc}")

    def _copy_table(self, conn: sqlite3.Connection, table: str) -> bool:
        columns = self._shared_columns(conn, table)
        if not columns:
            logger.warning(f"{_LOG} {table}: no column in common with the source, skipped")
            return True
        if _ROWID not in columns:
            columns = [_ROWID, *columns]
        projection = ", ".join(f'"{column}"' for column in columns)
        statement = (
            f'INSERT INTO main."{table}" ({projection}) '
            f'SELECT {projection} FROM {_SOURCE_SCHEMA}."{table}"{self._copy_filter(conn, table)}'
        )
        try:
            conn.execute(statement)
        except sqlite3.Error as exc:
            logger.error(f"{_LOG} {table}: not copied — {exc}")
            return False
        return True

    def _copy_filter(self, conn: sqlite3.Connection, table: str) -> str:
        if table != _PROVIDERS_TABLE:
            return ""
        if _PROVIDERS_ACTIVE_COLUMN not in self._columns(conn, _SOURCE_SCHEMA, table):
            return ""
        return f" WHERE {_PROVIDERS_ACTIVE_COLUMN} = 1"

    def _backfill_statement(self, conn: sqlite3.Connection, table: str) -> str | None:
        backfill = _TURN_AXIS_BACKFILLS.get(table)
        if backfill is None:
            return None
        legacy_column, statement = backfill
        if legacy_column not in self._columns(conn, _SOURCE_SCHEMA, table):
            return None
        return statement

    def _label_backfill(self, conn: sqlite3.Connection) -> str:
        columns = self._columns(conn, _SOURCE_SCHEMA, _LABEL_TABLE)
        shape = _LABEL_BY_OPENING_ROW if _LABEL_BY_OPENING_ROW in columns else "turn_id"
        return _LABEL_BACKFILLS[shape]

    def _backfill_timezones(self, conn: sqlite3.Connection) -> None:
        rows = conn.execute(
            f"SELECT id FROM main.{_USERS_TABLE} WHERE {_TIMEZONE_COLUMN} IS NULL"
        ).fetchall()
        for (user_id,) in rows:
            zone = self._telemetry_zone(int(user_id))
            if zone is None:
                continue
            try:
                conn.execute(_ZONE_BACKFILL, (zone, user_id))
            except sqlite3.Error as exc:
                logger.warning(
                    f"{_LOG} user {user_id}: {_TIMEZONE_COLUMN} not carried forward — {exc}"
                )

    def _telemetry_zone(self, user_id: int) -> str | None:
        candidates = [self._fm.get_telemetry_json_path(user_id)]
        if user_id == MASTER_USER_ID:
            candidates.append(self._fm.get_legacy_telemetry_json_path())
        for path in candidates:
            zone = self._zone_from_telemetry_file(path)
            if zone is not None:
                return zone
        return None

    def _zone_from_telemetry_file(self, path: Path) -> str | None:
        try:
            raw: object = json.loads(path.read_text(encoding="utf-8"))
        except FileNotFoundError:
            return None
        except (OSError, ValueError) as exc:
            logger.warning(f"{_LOG} cannot read telemetry file {path}: {exc}")
            return None
        if not isinstance(raw, dict):
            logger.warning(f"{_LOG} {path} is not a JSON object; ignoring it")
            return None
        zone = raw.get(_TELEMETRY_ZONE_KEY)
        return zone if is_timezone_name(zone) else None

    def _backfill_table(
        self,
        conn: sqlite3.Connection,
        table: str,
        statement: str,
        source: Path,
        params: tuple[object, ...] = (),
    ) -> None:
        try:
            conn.execute(statement, params)
        except sqlite3.Error as exc:
            message = (
                f"{_LOG} {table}: could not carry its rows forward from {source} — {exc}. "
                f"Nothing was lost: {source.name} is intact, and the next boot "
                "rebuilds this database from it."
            )
            logger.error(message)
            raise RuntimeError(message) from exc

    def _rebuild_index(self, conn: sqlite3.Connection, table: str) -> bool:
        try:
            conn.execute(f'INSERT INTO main."{table}"("{table}") VALUES(\'rebuild\')')
        except sqlite3.Error as exc:
            logger.error(f"{_LOG} {table}: index not rebuilt — {exc}")
            return False
        return True

    def _carry_sequences(self, conn: sqlite3.Connection) -> None:
        if not self._has_sequence_table(conn, _SOURCE_SCHEMA):
            return
        target_tables = self._table_names(conn, "main")
        rows = conn.execute(
            f"SELECT name, seq FROM {_SOURCE_SCHEMA}.sqlite_sequence"
        ).fetchall()
        for name, seq in rows:
            if name not in target_tables:
                continue
            current = conn.execute(
                "SELECT seq FROM main.sqlite_sequence WHERE name = ?", (name,)
            ).fetchone()
            if current is None:
                conn.execute(
                    "INSERT INTO main.sqlite_sequence (name, seq) VALUES (?, ?)", (name, seq)
                )
            elif current[0] < seq:
                conn.execute(
                    "UPDATE main.sqlite_sequence SET seq = ? WHERE name = ?", (seq, name)
                )

    def _write_lineage(
        self, conn: sqlite3.Connection, version: str, source: Path | None, failed: list[str]
    ) -> None:
        conn.execute(
            f"INSERT OR REPLACE INTO {_LINEAGE_TABLE} "
            "(version, source_file, completed_at, failed_tables) "
            "VALUES (?, ?, ?, ?)",
            (
                version,
                source.name if source else None,
                utc_now().isoformat(),
                _FAILED_TABLES_SEPARATOR.join(failed),
            ),
        )

    def _prune_old_databases(self, target: Path) -> None:
        legacy = self._legacy_database(target.parent)
        oldest_first = [legacy] if legacy.exists() else []
        oldest_first += [path for path, _ in self._versioned_databases(target.parent)]

        for path in oldest_first[:-_RETAINED_DATABASE_FILES]:
            if path == target:
                continue
            logger.info(f"{_LOG} pruning {path.name} (past the {_RETAINED_DATABASE_FILES}-file retention window)")
            self._remove_database_file(path)

    def _copyable_tables(self, conn: sqlite3.Connection) -> list[str]:
        virtual = self._virtual_tables(conn, "main")
        shadow_prefixes = tuple(f"{name}_" for name in virtual)
        return [
            table
            for table in self._table_names(conn, "main")
            if table not in virtual and not table.startswith(shadow_prefixes)
        ] + [table for table, module in virtual.items() if module == _VEC0_MODULE]

    @staticmethod
    def _table_names(conn: sqlite3.Connection, schema: str) -> set[str]:
        rows = conn.execute(
            f"SELECT name FROM {schema}.sqlite_master "
            "WHERE type = 'table' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\'"
        ).fetchall()
        return {name for (name,) in rows}

    @staticmethod
    def _has_sequence_table(conn: sqlite3.Connection, schema: str) -> bool:
        row = conn.execute(
            f"SELECT 1 FROM {schema}.sqlite_master WHERE name = 'sqlite_sequence'"
        ).fetchone()
        return row is not None

    @staticmethod
    def _virtual_tables(conn: sqlite3.Connection, schema: str) -> dict[str, str]:
        rows = conn.execute(
            f"SELECT name, sql FROM {schema}.sqlite_master "
            "WHERE type = 'table' AND sql LIKE 'CREATE VIRTUAL TABLE%'"
        ).fetchall()
        modules: dict[str, str] = {}
        for name, sql in rows:
            match = _VIRTUAL_MODULE_RE.search(sql)
            if match is None:
                logger.warning(f"{_LOG} {name}: cannot read its module from the DDL, skipped")
                continue
            modules[name] = match.group(1).lower()
        return modules

    @staticmethod
    def _columns(conn: sqlite3.Connection, schema: str, table: str) -> list[str]:
        rows = conn.execute(f'PRAGMA {schema}.table_info("{table}")').fetchall()
        return [str(row[1]) for row in rows]

    def _shared_columns(self, conn: sqlite3.Connection, table: str) -> list[str]:
        source_columns = set(self._columns(conn, _SOURCE_SCHEMA, table))
        return [c for c in self._columns(conn, "main", table) if c in source_columns]
