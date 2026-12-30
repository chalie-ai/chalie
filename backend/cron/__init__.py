from cron.base import IdleGatedJob, ScheduledJob, ScheduledJobProtocol
from cron.jobs.auto_archive import AutoArchiveJob
from cron.jobs.capability_sync import CapabilitySyncJob
from cron.jobs.idle_compaction import IdleCompactionJob
from cron.jobs.memory_conversion import MemoryConversionJob
from cron.jobs.memory_hygiene import MemoryHygieneJob
from cron.jobs.project_summary import ProjectSummaryJob
from cron.jobs.scheduled_items import ScheduledItemsDispatcherJob
from cron.jobs.skill_sync import SkillSyncJob

JOBS: tuple[ScheduledJob, ...] = (
    ScheduledItemsDispatcherJob(),
    CapabilitySyncJob(),
    MemoryHygieneJob(),
    MemoryConversionJob(),
    AutoArchiveJob(),
    IdleCompactionJob(),
    SkillSyncJob(),
    ProjectSummaryJob(),
)

__all__ = [
    "JOBS",
    "IdleGatedJob",
    "ScheduledJob",
    "ScheduledJobProtocol",
]
