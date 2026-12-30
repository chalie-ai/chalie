from __future__ import annotations

from typing import TYPE_CHECKING

from cron.base import ScheduledJob, llm_provider_configured

if TYPE_CHECKING:
    from pathlib import Path

    from services.skill_service import Skill
    from services.skill_sync_service import SkillSyncService


class SkillSyncJob(ScheduledJob):
    """Every minute: imports changed skills from ~/.agents/skills and fills in missing keywords and descriptions."""

    name = "skill_sync"

    def __init__(self) -> None:
        super().__init__()
        self._service: SkillSyncService | None = None
        self._changed: dict[Path, str] = {}
        self._pending: list[Skill] = []

    def _get_service(self) -> "SkillSyncService":
        from services.skill_sync_service import SkillSyncService

        if self._service is None:
            self._service = SkillSyncService()
        return self._service

    def should_run(self) -> bool:
        """Invoked by cron.runner._poll_and_dispatch on each minute poll."""
        if not super().should_run():
            return False
        service = self._get_service()
        self._changed = service.changed_inbox()
        self._pending = service.pending() if llm_provider_configured() else []
        return bool(self._changed or self._pending)

    def _run(self) -> str:
        """Invoked by ScheduledJob.execute once the cron gate passes."""
        service = self._get_service()
        imported = service.import_inbox(self._changed) if self._changed else []
        filled = service.fill_in(self._pending) if self._pending else []
        return f"imported={imported} filled={filled}"
