from __future__ import annotations

import logging
from typing import TYPE_CHECKING, cast

from cron.base import ScheduledJob, llm_provider_configured
from models.user import User
from services.local_settings_service import LocalSettingsService

if TYPE_CHECKING:
    from services.memory_hygiene_service import MemoryHygieneService

logger = logging.getLogger(__name__)


class MemoryHygieneJob(ScheduledJob):
    """Minute-aligned cron job for the nightly memory-hygiene tick."""

    name = "memory_hygiene"

    def __init__(self) -> None:
        super().__init__()
        self._services: dict[int, MemoryHygieneService] = {}

    def _service_for(self, user_id: int) -> "MemoryHygieneService":
        from services.memory_hygiene_service import MemoryHygieneService

        service = self._services.get(user_id)
        if service is None:
            service = MemoryHygieneService(user_id)
            self._services[user_id] = service
        return service

    def should_run(self) -> bool:
        if not LocalSettingsService.enabled(LocalSettingsService.MEMORY_HYGIENE):
            return False
        if not super().should_run():
            return False
        if not llm_provider_configured():
            return False
        return any(self._due(cast(int, user.id)) for user in self._active_users())

    def _due(self, user_id: int) -> bool:
        try:
            return self._service_for(user_id).due()
        except Exception:  # noqa: BLE001
            logger.exception("[CRON] %s: user %s failed the due check", self.name, user_id)
            return False

    def _run(self) -> str:
        ok = failed = 0
        for user in self._active_users():
            try:
                self._service_for(cast(int, user.id)).tick()
                ok += 1
            except Exception:  # noqa: BLE001
                logger.exception("[CRON] %s: user %s failed to tick", self.name, user.id)
                failed += 1
        return f"accounts ok={ok} failed={failed}"

    @staticmethod
    def _active_users() -> list[User]:
        return [user for user in User.ordered() if user.active]