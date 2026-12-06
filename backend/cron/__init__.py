from cron.base import IdleGatedJob, ScheduledJob, ScheduledJobProtocol
from cron.jobs.auto_archive import AutoArchiveJob
from cron.jobs.capability_sync import CapabilitySyncJob
from cron.jobs.garbage_collection import GarbageCollectionJob
from cron.jobs.idle_compaction import IdleCompactionJob
from cron.jobs.memory_conversion import MemoryConversionJob
from cron.jobs.memory_hygiene import MemoryHygieneJob
from cron.jobs.scheduled_items import ScheduledItemsDispatcherJob

JOBS: tuple[ScheduledJob, ...] = (
    ScheduledItemsDispatcherJob(),
    CapabilitySyncJob(),
    GarbageCollectionJob(),
    MemoryHygieneJob(),
    MemoryConversionJob(),
    AutoArchiveJob(),
    IdleCompactionJob(),
)

__all__ = [
    "JOBS",
    "IdleGatedJob",
    "ScheduledJob",
    "ScheduledJobProtocol",
]
