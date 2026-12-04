"""AutoArchiveJob — hourly cron job for the idle-thread archive sweep.

Mirrors :class:`~cron.jobs.garbage_collection.GarbageCollectionJob`: NOT
idle-gated — the sweep is housekeeping over threads nobody is using, so it runs
on schedule regardless of user activity and never on the idle-gated cognition
path. Its cron fields other than ``minute`` stay at :class:`~cron.base.
ScheduledJob`'s ``"*"`` default, so it fires once at the top of every hour.

The Brain setting that switches it on is read by the service, not here: the
sweep is off while no ``settings`` row exists, and that shape has one owner
(:class:`~services.thread_archive_service.ThreadArchiveService`). A pass with
the setting off does nothing and says so.
"""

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
        """Run one idle-archive pass. Implements the base ``_run`` work hook (the
        cron runner calls ``execute`` → logs this detail). A raising sweep
        propagates to the runner, which logs it — no local swallow."""
        result = ThreadArchiveService().run()
        return f"days={result.days} archived={result.archived}"
