"""Cron job driving the one-time first-boot memory conversion until it is done."""

from __future__ import annotations

from typing import TYPE_CHECKING

from cron.base import ScheduledJob, llm_provider_configured

if TYPE_CHECKING:
    from services.memory_conversion_service import MemoryConversionService


class MemoryConversionJob(ScheduledJob):
    """Minute-aligned cron job for the one-time memory conversion.

    Uses ``MemoryConversionService.due()`` as the per-minute gate instead of a
    cron field, so the very first boot after an upgrade starts converting at
    the next tick and nothing fires once the done marker is stored. The service
    instance is cached on the job so its done flag survives across ticks.
    """

    name = "memory_conversion"

    def __init__(self) -> None:
        super().__init__()
        self._service: MemoryConversionService | None = None

    def _get_service(self) -> "MemoryConversionService":
        """Lazily create and cache the service instance."""
        from services.memory_conversion_service import MemoryConversionService

        if self._service is None:
            self._service = MemoryConversionService()
        return self._service

    def should_run(self) -> bool:
        """Base cron match, plus LLM provider and the service's due() gate.

        Silent while ``llm_provider_configured`` is False: the job evaluates
        every minute and would spam if it logged on every skip. The service's
        ``due()`` is the single source of truth for whether records remain —
        it is False once the done marker exists, and False for the hour after a
        crashed batch.
        """
        if not super().should_run():
            return False
        if not llm_provider_configured():
            return False
        return self._get_service().due()

    def _run(self) -> str:
        """Convert the pending batches and return the service's status string."""
        return self._get_service().tick()
