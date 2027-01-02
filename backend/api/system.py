import json
import logging
import os
import sqlite3
from typing import TYPE_CHECKING, cast

from flask import g, request
from flask.typing import ResponseReturnValue
from flask_restx import Namespace, Resource

from abilities.goal_critic import GoalCriticAbility
from exceptions import EndpointError
from models.memory import MemoryRow
from models.tool_call import ToolCall
from services.turn_compaction_service import COMPACTIONS
from services.file_mapper_service import FileMapperService
from services.llm_log_service import LlmLogService, VALID_WINDOWS
from services.locale_service import format_date
from services.time_utils import utc_now
from services.update_service import UpdateService
from utils.logger import LOG_FILE_PATH as _LOG_FILE_PATH
from .auth import require_auth, require_master, requested_account
from .dto import Error, expects, register_dto, responds
from .dto.boundary import error
from .dto.health import ClientTelemetry, Health
from .dto.network import NetworkState, NetworkUpdate, NetworkUpdateResult
from .dto.observability_errors import ErrorsList, LogError
from .dto.observability_records import RecordsPage
from .dto.observability_tools import ToolUsage, ToolUsageList
from .dto.readiness import Readiness
from .dto.setting import Setting, SettingWrite
from .dto.system_status import SystemStatus
from .dto.update import UpdateResult
from .dto.write_queue import WriteQueueStats

if TYPE_CHECKING:
    from pathlib import Path
    from werkzeug.datastructures import FileStorage

logger = logging.getLogger(__name__)

health_ns = Namespace("health", description="Liveness, readiness, and metrics probes", path="/")
system_ns = Namespace("system", description="System operations", path="/api/system")

_RECORDS_LIMIT = 250
_USAGE_EXCLUDED_TOOLS = ("compaction", "tool_compaction", "trail_compaction", *COMPACTIONS, GoalCriticAbility.NAME, "thinking")

_LOG_TAIL_BYTES = 256 * 1024
_ERROR_LEVELS = frozenset({"ERROR", "CRITICAL"})
_ERROR_CAP = 200

_SECURE_FILE_MODE = 0o600

_HEALTH_DTOS = (Health, ClientTelemetry, Readiness, Error)
_SYSTEM_DTOS = (
    SystemStatus,
    RecordsPage,
    ToolUsage,
    ToolUsageList,
    WriteQueueStats,
    LogError,
    ErrorsList,
    Setting,
    SettingWrite,
    NetworkState,
    NetworkUpdate,
    NetworkUpdateResult,
    UpdateResult,
    Error,
)
register_dto(health_ns, *_HEALTH_DTOS)
register_dto(system_ns, *_SYSTEM_DTOS)

_H = health_ns.models
_S = system_ns.models


def _health() -> Health:
    from consumer import APP_VERSION
    return Health(status="ok", version=APP_VERSION)


def _persist_heartbeat(data: dict[str, object], user_id: int) -> None:
    from services.client_context_service import ClientContextService
    from services.locale_service import save_timezone

    if "timezone" in data:
        save_timezone(user_id, data.pop("timezone"))
    if data:
        ClientContextService().save(data, user_id)


@health_ns.route("/health")
class HealthResource(Resource):
    @health_ns.doc(description="Liveness probe — no auth required.")
    @health_ns.response(200, "OK", model=_H["Health"])
    def get(self) -> ResponseReturnValue:
        return _health().model_dump(mode="json"), 200

    @require_auth
    @health_ns.expect(_H["ClientTelemetry"])
    @health_ns.response(200, "OK", model=_H["Health"])
    @health_ns.response(401, "Authentication required", model=_H["Error"])
    @responds(Health, code=200)
    @expects(ClientTelemetry)
    @health_ns.doc(description="Heartbeat ingest — requires a session, saves client context best-effort.")
    def post(self, dto: ClientTelemetry) -> Health:
        data = dto.model_dump(mode="json")
        try:
            if data:
                _persist_heartbeat(data, cast(int, g.user_id))
        except Exception as e:
            logger.warning(f"[HEALTH] Failed to save client context: {e}")
        return _health()


@health_ns.route("/ready")
class ReadinessResource(Resource):
    @health_ns.doc(description="Readiness probe — 200 only when SQLite, MemoryStore, and embeddings are ready.")
    @health_ns.response(200, "Ready", model=_H["Readiness"])
    @health_ns.response(503, "Not ready", model=_H["Readiness"])
    @responds(Readiness, code=200)
    def get(self) -> ResponseReturnValue:
        from services.preflight_service import run_preflight
        components = run_preflight()
        ready = all(c.get("status") == "ok" for c in components.values())
        dto = Readiness(ready=ready, **components)
        return dto.model_dump(mode="json"), (200 if ready else 503)


@health_ns.route("/metrics")
class MetricsResource(Resource):
    @require_master
    @health_ns.doc(description="Metrics dashboard — raw passthrough of the service-owned shape.")
    @health_ns.response(200, "Metrics dashboard (opaque service-owned body)")
    @health_ns.response(403, "Master account required", model=_H["Error"])
    @health_ns.response(500, "Failed to retrieve metrics", model=_H["Error"])
    @responds(code=200)
    def get(self) -> ResponseReturnValue:
        try:
            from services.metrics_service import MetricsService
            return MetricsService().get_dashboard_data()
        except Exception as e:
            logger.exception(f"[REST API] Metrics error: {e}")
            return error("Failed to retrieve metrics", 500)


@system_ns.route("/status")
class SystemStatusResource(Resource):
    @require_auth
    @system_ns.doc(description="Comprehensive system health and diagnostics.")
    @system_ns.response(200, "System health (ok or degraded — both 200)", model=_S["SystemStatus"])
    @system_ns.response(500, "Status check failed", model=_S["Error"])
    @responds(SystemStatus, code=200)
    def get(self) -> SystemStatus | ResponseReturnValue:
        try:
            from services.memory_client import MemoryClientService

            store = MemoryClientService.create_connection()
            status = "ok"
            memory: dict[str, object] = {}
            storage: dict[str, object] = {}
            memory_store_error: str | None = None
            database_error: str | None = None

            try:
                store.ping()
                memory["working_memory_keys"] = len(store.keys("working_memory:*"))
            except Exception as e:
                status = "degraded"
                memory_store_error = str(e)

            try:
                storage["memories"] = MemoryRow.count(cast(int, g.user_id))
            except sqlite3.OperationalError as e:
                logger.warning(f"[SYSTEM] Count query failed for 'memories': {e}")
                storage["memories"] = -1
                status = "degraded"
            except Exception as e:
                logger.warning(f"[SYSTEM] Count query failed for 'memories': {e}")
                storage["memories"] = -1

            return SystemStatus(
                status=status,
                memory=memory,
                storage=storage,
                memory_store_error=memory_store_error,
                database_error=database_error,
            )
        except Exception as e:
            logger.exception(f"[REST API] System status error: {e}")
            return error("System status check failed", 500)


@system_ns.route("/observability/records")
class ObservabilityRecordsResource(Resource):
    @require_auth
    @system_ns.doc(description="Paginated browser over the memory index, newest memory first.")
    @system_ns.param("offset", "Rows to skip (>=0)", _in="query")
    @system_ns.param("q", "Substring filter on line, body or keyword", _in="query")
    @system_ns.response(200, "Records page", model=_S["RecordsPage"])
    @system_ns.response(400, "invalid offset", model=_S["Error"])
    @system_ns.response(500, "Failed to retrieve records", model=_S["Error"])
    @responds(RecordsPage, code=200)
    def get(self) -> RecordsPage | ResponseReturnValue:
        try:
            raw_offset = request.args.get("offset", "0")
            try:
                offset = int(raw_offset)
            except (ValueError, TypeError):
                return error("invalid offset", 400)
            if offset < 0:
                return error("invalid offset", 400)

            q = (request.args.get("q", "") or "").strip()[:200] or None

            records, has_more = MemoryRow.records_page(
                cast(int, g.user_id), offset, _RECORDS_LIMIT, q
            )
            rows: list[dict[str, object]] = [
                {
                    "id": record.id,
                    "happened_on": record.happened_on,
                    "line": record.line,
                    "body": record.body,
                    "keywords": record.keywords,
                    "links_out": [
                        {"id": pointer.id, "happened_on": pointer.happened_on, "line": pointer.line}
                        for pointer in record.links_out
                    ],
                    "linked_from": [
                        {"id": pointer.id, "happened_on": pointer.happened_on, "line": pointer.line}
                        for pointer in record.linked_from
                    ],
                }
                for record in records
            ]
            return RecordsPage(
                generated_at=utc_now(),
                rows=rows,
                offset=offset,
                limit=_RECORDS_LIMIT,
                returned=len(records),
                has_more=has_more,
            )
        except Exception as e:
            logger.exception(f"[REST API] observability/records error: {e}")
            return error("Failed to retrieve records", 500)


@system_ns.route("/observability/tools")
class ObservabilityToolsResource(Resource):
    @require_auth
    @system_ns.response(200, "Tool usage list", model=_S["ToolUsageList"])
    @system_ns.response(500, "Failed to retrieve tool data", model=_S["Error"])
    @system_ns.doc(description="Tool usage counts from tool_calls — count + last_used per tool.")
    @responds(ToolUsageList, code=200)
    def get(self) -> ToolUsageList | ResponseReturnValue:
        try:
            rows = ToolCall.usage_counts(cast(int, g.user_id), _USAGE_EXCLUDED_TOOLS)
            return ToolUsageList(
                generated_at=utc_now(),
                tools=[
                    ToolUsage(
                        tool_name=cast(str, r["tool_name"]),
                        count=cast(int, r["count"]),
                        last_used_at=cast(str, r["last_used_at"]),
                    )
                    for r in (rows or [])
                ],
            )
        except Exception as e:
            logger.exception(f"[REST API] observability/tools error: {e}")
            return error("Failed to retrieve tool data", 500)


@system_ns.route("/observability/token-usage")
class ObservabilityTokenUsageResource(Resource):
    @require_auth
    @system_ns.param("window", "hour (last 60 minutes) | day (latest 24 hours) | week (latest 7 days) | month (latest 30 days) | lifetime (default day)", _in="query")
    @system_ns.param("account", "user id or 'all' — master only; defaults to the master's own usage", _in="query")
    @system_ns.response(200, "Token usage (opaque service-owned body)")
    @system_ns.response(422, "Invalid window", model=_S["Error"])
    @system_ns.response(500, "Failed to retrieve token usage data", model=_S["Error"])
    @system_ns.doc(description="Token usage by time window and model, with dates and hours in the caller's time zone.")
    @responds(code=200)
    def get(self) -> ResponseReturnValue:
        window = request.args.get("window", "day")
        if window not in VALID_WINDOWS:
            return error(f"Invalid window '{window}'. Use: {', '.join(sorted(VALID_WINDOWS))}", 422)
        try:
            user_id = requested_account(allow_all=True)
        except EndpointError as exc:
            return error(str(exc), exc.status)
        all_accounts = user_id is None
        try:
            return LlmLogService.token_usage(
                window=window, viewer_id=cast(int, g.user_id), user_id=user_id, all_accounts=all_accounts,
            )
        except Exception as e:
            logger.exception(f"[REST API] observability/token-usage error: {e}")
            return error("Failed to retrieve token usage data", 500)


@system_ns.route("/observability/world-state")
class ObservabilityWorldStateResource(Resource):
    @require_auth
    @system_ns.response(200, "World state (opaque service-owned body)")
    @system_ns.response(500, "Failed to retrieve world state", model=_S["Error"])
    @system_ns.doc(description="World-state inputs — the raw telemetry snapshot — plus the rendered locale line.")
    @responds(code=200)
    def get(self) -> ResponseReturnValue:
        try:
            from services.prompt_service import PromptService
            from services.telemetry_service import TelemetryService

            user_id = cast(int, g.user_id)
            return {
                "inputs": {
                    "telemetry": TelemetryService.read(user_id).as_dict(),
                },
                "rendered": PromptService.locale_line(user_id),
            }
        except Exception:
            logger.exception("[REST API] observability/world-state error")
            return error("Failed to retrieve world state", 500)


@system_ns.route("/observability/write-queue")
class ObservabilityWriteQueueResource(Resource):
    @require_master
    @system_ns.response(200, "Write queue stats", model=_S["WriteQueueStats"])
    @system_ns.response(403, "Master account required", model=_S["Error"])
    @system_ns.response(500, "Failed to retrieve write queue stats", model=_S["Error"])
    @system_ns.doc(description="Write queue runtime statistics: backlog, completed writes, error count.")
    @responds(WriteQueueStats, code=200)
    def get(self) -> WriteQueueStats | ResponseReturnValue:
        try:
            from services.write_queue_service import get_write_queue
            stats = get_write_queue().get_stats()
            return WriteQueueStats(
                queue_size=stats["queue_size"],
                processed=stats["processed"],
                errors=stats["errors"],
            )
        except Exception as e:
            logger.exception(f"[REST API] observability/write-queue error: {e}")
            return error("Failed to retrieve write queue stats", 500)


def _tail_error_lines(user_id: int) -> list[dict[str, object]]:
    try:
        size = os.path.getsize(_LOG_FILE_PATH)
    except OSError:
        return []

    errors: list[dict[str, object]] = []
    try:
        fh_cm = open(_LOG_FILE_PATH, "r", errors="replace")
    except OSError:
        return []

    with fh_cm as fh:
        if size > _LOG_TAIL_BYTES:
            fh.seek(size - _LOG_TAIL_BYTES)
            fh.readline()
        for raw in fh:
            try:
                entry = json.loads(raw)
            except ValueError:
                continue
            if entry.get("level") in _ERROR_LEVELS:
                errors.append(
                    {
                        "timestamp": format_date(entry.get("timestamp", ""), user_id) or "",
                        "message": entry.get("message", ""),
                    }
                )

    errors.reverse()
    return errors[:_ERROR_CAP]


@system_ns.route("/observability/errors")
class ObservabilityErrorsResource(Resource):
    @require_master
    @system_ns.response(200, "Recent error log lines", model=_S["ErrorsList"])
    @system_ns.response(403, "Master account required", model=_S["Error"])
    @system_ns.response(500, "Failed to retrieve error log", model=_S["Error"])
    @system_ns.doc(description="Recent ERROR and CRITICAL log lines, newest first.")
    @responds(ErrorsList, code=200)
    def get(self) -> ErrorsList | ResponseReturnValue:
        try:
            return ErrorsList(
                generated_at=utc_now(),
                errors=[
                    LogError(
                        timestamp=cast(str, e["timestamp"]),
                        message=cast(str, e["message"]),
                    )
                    for e in _tail_error_lines(cast(int, g.user_id))
                ],
            )
        except Exception as e:
            logger.exception(f"[REST API] observability/errors error: {e}")
            return error("Failed to retrieve error log", 500)


@system_ns.route("/settings/<key>")
@system_ns.param("key", "Setting key", _in="path")
class SettingsResource(Resource):
    @require_master
    @system_ns.response(200, "Setting value", model=_S["Setting"])
    @system_ns.response(403, "Master account required", model=_S["Error"])
    @system_ns.response(500, "Failed to get setting", model=_S["Error"])
    @system_ns.doc(description="Read an opaque setting by key.")
    @responds(Setting, code=200)
    def get(self, key: str) -> Setting | ResponseReturnValue:
        from models.setting import Setting as SettingModel
        try:
            return Setting(key=key, value=SettingModel.get_value(key))
        except Exception as e:
            logger.exception(f"[REST API] get setting error: {e}")
            return error("Failed to get setting", 500)

    @require_master
    @system_ns.expect(_S["SettingWrite"])
    @system_ns.response(403, "Master account required", model=_S["Error"])
    @system_ns.response(200, "Setting written (value or null on delete)", model=_S["Setting"])
    @system_ns.response(500, "Failed to save setting", model=_S["Error"])
    @responds(Setting, code=200)
    @expects(SettingWrite)
    @system_ns.doc(description="Write an opaque setting; an empty value deletes it.")
    def put(self, key: str, dto: SettingWrite) -> Setting | ResponseReturnValue:
        from models.setting import Setting as SettingModel
        try:
            value = dto.value
            if not value:
                SettingModel.delete_key(key)
            else:
                SettingModel.set(key, str(value))
            return Setting(key=key, value=value or None)
        except Exception as e:
            logger.exception(f"[REST API] set setting error: {e}")
            return error("Failed to save setting", 500)


def _save_secure(upload: "FileStorage", path: "Path") -> None:
    fd = os.open(str(path), os.O_WRONLY | os.O_CREAT | os.O_TRUNC, _SECURE_FILE_MODE)
    with os.fdopen(fd, "wb") as sink:
        upload.save(sink)


def _store_tls_material(cert: "FileStorage", key: "FileStorage") -> bool:
    import ssl
    secure_dir = FileMapperService.get_secure_dir()
    secure_dir.mkdir(parents=True, exist_ok=True)
    cert_path = FileMapperService.get_ssl_cert_path()
    key_path = FileMapperService.get_ssl_key_path()
    tmp_cert = cert_path.with_name(cert_path.name + ".tmp")
    tmp_key = key_path.with_name(key_path.name + ".tmp")
    _save_secure(cert, tmp_cert)
    _save_secure(key, tmp_key)
    try:
        ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER).load_cert_chain(str(tmp_cert), str(tmp_key))
    except OSError as exc:
        logger.warning("[SSL] uploaded certificate/key rejected: %s", exc)
        tmp_cert.unlink(missing_ok=True)
        tmp_key.unlink(missing_ok=True)
        return False
    os.replace(tmp_cert, cert_path)
    os.replace(tmp_key, key_path)
    return True


@system_ns.route("/network")
class NetworkResource(Resource):
    @require_master
    @system_ns.response(200, "Current deployment domain + TLS state", model=_S["NetworkState"])
    @system_ns.response(403, "Master account required", model=_S["Error"])
    @system_ns.response(500, "Failed to read network settings", model=_S["Error"])
    @system_ns.doc(description="Current deployment domain + TLS state for the System page.")
    @responds(NetworkState, code=200)
    def get(self) -> NetworkState | ResponseReturnValue:
        from models.setting import Setting as SettingModel
        try:
            return NetworkState(
                deployment_domain=SettingModel.get_value(SettingModel.DEPLOYMENT_DOMAIN) or "",
                ssl_enabled=SettingModel.get_bool(SettingModel.SSL_ENABLED),
                ssl_cert_present=FileMapperService.get_ssl_cert_path().is_file(),
            )
        except Exception:
            logger.exception("[REST API] network state error")
            return error("Failed to read network settings", 500)

    @require_master
    @system_ns.expect(_S["NetworkUpdate"])
    @system_ns.response(403, "Master account required", model=_S["Error"])
    @system_ns.response(200, "Saved — restarting to apply", model=_S["NetworkUpdateResult"])
    @system_ns.response(422, "Invalid certificate/key, or SSL enabled without one", model=_S["Error"])
    @system_ns.response(500, "Failed to save network settings", model=_S["Error"])
    @responds(NetworkUpdateResult, code=200)
    @expects(NetworkUpdate, source="form")
    @system_ns.doc(description="Persist deployment domain + TLS config, then restart to apply.")
    def put(self, dto: NetworkUpdate) -> NetworkUpdateResult | ResponseReturnValue:
        from models.setting import Setting as SettingModel
        from services.restart_service import request_restart
        try:
            if (dto.ssl_cert is None) != (dto.ssl_key is None):
                return error("Certificate and key must be supplied together", 422)
            if dto.ssl_cert is not None and dto.ssl_key is not None \
                    and not _store_tls_material(dto.ssl_cert, dto.ssl_key):
                return error("Certificate and key are not a valid pair", 422)

            cert_ready = (FileMapperService.get_ssl_cert_path().is_file()
                          and FileMapperService.get_ssl_key_path().is_file())
            if dto.ssl_enabled and not cert_ready:
                return error("Cannot enable SSL without a certificate and key", 422)

            SettingModel.set(SettingModel.DEPLOYMENT_DOMAIN, dto.deployment_domain)
            SettingModel.set_bool(SettingModel.SSL_ENABLED, dto.ssl_enabled)

            request_restart()
            return NetworkUpdateResult(ssl_enabled=dto.ssl_enabled, restarting=True)
        except Exception:
            logger.exception("[REST API] network update error")
            return error("Failed to save network settings", 500)


@system_ns.route("/update")
class UpdateResource(Resource):
    @require_master
    @system_ns.response(202, "Update started — the server restarts itself", model=_S["UpdateResult"])
    @system_ns.response(403, "Master account required", model=_S["Error"])
    @system_ns.response(409, "No chalie command installed", model=_S["UpdateResult"])
    @system_ns.response(500, "Failed to start the update", model=_S["Error"])
    @responds(UpdateResult, code=202)
    @system_ns.doc(description="Run the installer's `chalie update` CLI detached so the server pulls and restarts itself.")
    def post(self) -> ResponseReturnValue:
        try:
            if UpdateService.cli_path() is None:
                return {"updating": False, "reason": "The chalie command is not installed on this server"}, 409
            if not UpdateService.start():
                return error("Failed to start the update", 500)
            return {"updating": True}, 202
        except Exception:
            logger.exception("[REST API] server update error")
            return error("Failed to start the update", 500)
