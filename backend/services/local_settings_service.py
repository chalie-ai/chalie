import json
import logging
from typing import ClassVar, cast

from services.file_mapper_service import FileMapperService

logger = logging.getLogger(__name__)


class LocalSettingsService:
    """Optional per-instance switches from data/settings.json, loaded once at start."""

    VOICE_SYNTHESIS: ClassVar[str] = "voice_synthesis"
    MEMORY_HYGIENE: ClassVar[str] = "memory_hygiene"
    PROJECT_SUMMARY: ClassVar[str] = "project_summary"

    _KNOWN_KEYS: ClassVar[frozenset[str]] = frozenset({VOICE_SYNTHESIS, MEMORY_HYGIENE, PROJECT_SUMMARY})
    _SWITCHES: ClassVar[dict[str, bool]] = {}

    @classmethod
    def load(cls) -> None:
        path = FileMapperService.get_data_path("settings.json")
        if not path.exists():
            return
        try:
            raw: object = json.loads(path.read_text(encoding="utf-8"))
        except ValueError as e:
            raise ValueError(f"Invalid JSON in {path}: {e}") from e
        if not isinstance(raw, dict):
            raise ValueError(f"Expected a JSON object in {path}, got {type(raw).__name__}.")
        parsed = cast("dict[str, object]", raw)
        unknown = sorted(key for key in parsed if key not in cls._KNOWN_KEYS)
        if unknown:
            raise ValueError(
                f"Unknown key(s) {unknown} in {path}; known keys are {sorted(cls._KNOWN_KEYS)}."
            )
        switches: dict[str, bool] = {}
        for key, value in parsed.items():
            if type(value) is not bool:
                raise ValueError(f"Value of {key!r} in {path} must be a boolean, got {type(value).__name__}.")
            switches[key] = value
        cls._SWITCHES.clear()
        cls._SWITCHES.update(switches)
        disabled = sorted(key for key, value in switches.items() if not value)
        logger.info(f"[Settings] Loaded {path}; switches set to false: {disabled if disabled else 'none'}")

    @classmethod
    def enabled(cls, key: str) -> bool:
        return cls._SWITCHES.get(key, True)