from __future__ import annotations

from typing import TYPE_CHECKING

from cron.base import ScheduledJob, llm_provider_configured

if TYPE_CHECKING:
    from services.memory_hygiene_service import MemoryHygieneService


class MemoryHygieneJob(ScheduledJob):
    """Minute-aligned cron job for the nightly memory-hygiene tick."""

    name = "memory_hygiene"

    def __init__(self) -> None:
        super().__init__()
        self._service: MemoryHygieneService | None = None

    def _get_service(self) -> "MemoryHygieneService":
        from services.memory_hygiene_service import MemoryHygieneService

        if self._service is None:
            self._service = MemoryHygieneService()
        return self._service

    def should_run(self) -> bool:
        """Invoked by cron.runner._poll_and_dispatch on each minute poll."""
        if not super().should_run():
            return False
        if not llm_provider_configured():
            return False
        return self._get_service().due()

    def _run(self) -> str:
        """Invoked by ScheduledJob.execute once the cron gate passes."""
        return self._get_service().tick()
