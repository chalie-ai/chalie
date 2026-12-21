import json
import logging
import os
import threading
import time

from models.telemetry import Telemetry
from services.file_mapper_service import FileMapperService

logger = logging.getLogger(__name__)


class TelemetryService:
    """Per-account JSON-file snapshot of the last client heartbeat."""

    _cache: dict[int, Telemetry] = {}
    _lock = threading.Lock()

    @classmethod
    def write(cls, user_id: int, ctx: dict[str, object]) -> None:
        ctx["saved_at"] = time.time()
        path = FileMapperService.get_telemetry_json_path(user_id)
        path.parent.mkdir(parents=True, exist_ok=True)
        tmp = path.with_name(path.name + ".tmp")
        with cls._lock:
            with open(tmp, "w", encoding="utf-8") as fh:
                json.dump(ctx, fh)
            os.replace(tmp, path)
            cls._cache[user_id] = Telemetry(ctx)

    @classmethod
    def read(cls, user_id: int) -> Telemetry:
        cached = cls._cache.get(user_id)
        if cached is not None:
            return cached
        path = FileMapperService.get_telemetry_json_path(user_id)
        try:
            raw: object = json.loads(path.read_text(encoding="utf-8"))
        except FileNotFoundError:
            raw = {}
        except (OSError, ValueError) as exc:
            logger.warning(f"[TELEMETRY] Could not read {path}: {exc}")
            raw = {}
        if not isinstance(raw, dict):
            logger.warning(f"[TELEMETRY] {path} is not a JSON object; ignoring it")
            raw = {}
        telemetry = Telemetry(raw)
        cls._cache[user_id] = telemetry
        return telemetry