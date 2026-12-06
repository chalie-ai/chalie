from __future__ import annotations

from typing import TYPE_CHECKING

from cron.base import ScheduledJob, llm_provider_configured

if TYPE_CHECKING:
    from services.memory_conversion_service import MemoryConversionService


class MemoryConversionJob(ScheduledJob):
    """Minute-aligned cron job for the one-time memory conversion."""

    name = "memory_conversion"

    def __init__(self) -> None:
        super().__init__()
        self._service: MemoryConversionService | None = None

    def _get_service(self) -> "MemoryConversionService":
        from services.memory_conversion_service import MemoryConversionService

        if self._service is None:
            self._service = MemoryConversionService()
        return self._service

    def should_run(self) -> bool:
        """Invoked by cron.runner._poll_and_dispatch on each minute poll."""
        if not super().should_run():
            return False
        self._get_service().pin_source()
        if not llm_provider_configured():
            return False
        return self._get_service().due()

    def _run(self) -> str:
        """Invoked by ScheduledJob.execute once the cron gate passes."""
        return self._get_service().tick()
