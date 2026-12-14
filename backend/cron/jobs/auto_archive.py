from __future__ import annotations

import logging

from cron.base import ScheduledJob
from services.thread_archive_service import ThreadArchiveService

logger = logging.getLogger(__name__)


class AutoArchiveJob(ScheduledJob):
    """Hourly cron job: archive every thread of the thread list whose newest
    activity is older than the window the person chose."""

    name = "auto_archive"
    minute = "0"

    def _run(self) -> str:
        """Invoked by the cron runner via ScheduledJob.execute"""
        result = ThreadArchiveService().run()
        return f"days={result.days} archived={result.archived}"
