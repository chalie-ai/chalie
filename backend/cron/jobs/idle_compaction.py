from __future__ import annotations

import logging
from datetime import timedelta

from configs.enums.channels import Channel
from cron.base import ScheduledJob, llm_provider_configured
from models.thread import Thread
from services.thread_archive_service import ThreadArchiveService

logger = logging.getLogger(__name__)

_IDLE_FOR = timedelta(minutes=15)
_CONTEXT_ABOVE = 0.5


class IdleCompactionJob(ScheduledJob):
    """Minute-aligned cron job compacting an idle thread whose stored context fraction is over half."""

    name = "idle_compaction"

    def __init__(self) -> None:
        super().__init__()
        self._failed: set[tuple[str, int]] = set()

    def should_run(self) -> bool:
        return super().should_run() and llm_provider_configured()

    @staticmethod
    def _candidates() -> list[tuple[str, int]]:
        return Thread.idle_candidates(_IDLE_FOR, (Channel.USER.value,), context_above=_CONTEXT_ABOVE)

    def _run(self) -> str:
        """Invoked by the cron runner through ScheduledJob.execute, once a minute."""
        from controllers.message_processor import MessageProcessor  # noqa: PLC0415

        candidates = self._candidates()
        self._failed &= set(candidates)
        compacted = failed = 0
        for thread in candidates:
            if (
                thread in self._failed
                or thread not in self._candidates()
                or ThreadArchiveService.refusal(*thread) is not None
            ):
                continue
            try:
                folded = MessageProcessor.compact_idle(*thread)
            except Exception:  # noqa: BLE001
                logger.exception("[CRON] %s: thread %s on %s failed to compact", self.name, thread[1], thread[0])
                self._failed.add(thread)
                failed += 1
                continue
            compacted += int(folded)
        return f"candidates={len(candidates)} compacted={compacted} failed={failed}"
