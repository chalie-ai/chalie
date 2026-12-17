import logging
from abc import ABC, abstractmethod
from pathlib import Path

import yaml

from models.tool_config import ToolConfig
from exceptions import VaultLockedError

logger = logging.getLogger(__name__)


class AbstractCapability(ABC):
    """Abstract base class that every capability plugin must subclass."""

    def __init__(self, manifest_path: Path, user_id: int) -> None:
        self._manifest_path = manifest_path
        self._connected: bool = False
        self._manifest_cache: dict[str, object] | None = None
        self.user_id: int = user_id

    @abstractmethod
    def get_id(self) -> str:
        ...

    @abstractmethod
    def configure(self, credentials: dict[str, object]) -> None:
        ...

    @abstractmethod
    def connect(self) -> bool:
        ...

    @abstractmethod
    def disconnect(self) -> None:
        ...

    @abstractmethod
    def ingest(self) -> list[object]:
        ...

    @abstractmethod
    def understand(self, items: list[object]) -> list[object]:
        ...

    @abstractmethod
    def _do_monitor(self) -> None:
        ...

    def monitor(self) -> None:
        self._do_monitor()

    @abstractmethod
    def get_tools(self) -> list[dict[str, object]]:
        ...

    def get_manifest(self) -> dict[str, object]:
        if self._manifest_cache is None:
            with open(self._manifest_path, encoding="utf-8") as fh:
                self._manifest_cache = yaml.safe_load(fh)
        return self._manifest_cache

    def store_credential(self, key: str, value: str) -> None:
        try:
            ToolConfig.set_encrypted(self.user_id, self.get_id(), key, value)
        except Exception as exc:
            logger.error(
                "[%s] store_credential(%r) failed: %s",
                self.get_id(), key, exc,
                exc_info=True,
            )
            raise

    def load_credential(self, key: str) -> str | None:
        try:
            return ToolConfig.get_encrypted(self.user_id, self.get_id(), key)
        except VaultLockedError:
            raise
        except Exception as exc:
            logger.warning(
                "[%s] load_credential(%r) failed (returning None): %s",
                self.get_id(), key, exc,
            )
            return None

    def delete_credentials(self, *, keep: tuple[str, ...] = ()) -> None:
        try:
            ToolConfig.delete_all(self.user_id, self.get_id(), keep=keep)
        except Exception as exc:
            logger.error(
                "[%s] delete_credentials() failed: %s",
                self.get_id(), exc,
                exc_info=True,
            )

    def unavailable_reason(self) -> str | None:
        return None

    def status_note(self) -> str | None:
        return None

    def setup_pending(self) -> bool:
        return False

    def setup_code(self) -> str | None:
        return None

    def is_connected(self) -> bool:
        return self._connected
