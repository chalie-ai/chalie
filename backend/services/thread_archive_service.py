from __future__ import annotations

import logging
from dataclasses import dataclass
from datetime import timedelta
from typing import ClassVar

from abilities.message_subagent import awaits_reply
from configs.enums.channels import Channel
from models.setting import Setting
from models.thread import Thread
from models.turn_execution import TurnExecution

logger = logging.getLogger(__name__)


@dataclass(frozen=True)
class AutoArchiveResult:
    """What one idle-archive pass reports: the idle window it ran against (None =
    the setting is off) and how many threads it archived."""

    days: int | None
    archived: int


def thread_list_channels() -> tuple[str, ...]:
    return tuple(sorted({Channel.USER.value, Channel.SCHEDULE.value}))


class ThreadArchiveService:
    """The shared archive rule, and the hourly idle sweep that uses it."""

    WORKING: ClassVar[str] = "This thread is still working. {verb} it once it finishes."
    SUBAGENT: ClassVar[str] = "A subagent in this thread is still working. {verb} it once it finishes."
    SCHEDULE: ClassVar[str] = "A schedule's thread can't be archived. Delete the schedule to stop it."

    @staticmethod
    def refusal(channel: str, turn_id: int, verb: str = "Archive") -> str | None:
        if TurnExecution.open_turn(channel, turn_id) is not None:
            return ThreadArchiveService.WORKING.format(verb=verb)
        return ThreadArchiveService.subagent_refusal(channel, turn_id, verb)

    @staticmethod
    def subagent_refusal(channel: str, turn_id: int, verb: str = "Archive") -> str | None:
        if awaits_reply(channel, turn_id):
            return ThreadArchiveService.SUBAGENT.format(verb=verb)
        return None

    @staticmethod
    def schedule_refusal(channel: str) -> str | None:
        if channel == Channel.SCHEDULE.value:
            return ThreadArchiveService.SCHEDULE
        return None

    @staticmethod
    def archive_refusal(channel: str, turn_id: int) -> str | None:
        reason = ThreadArchiveService.schedule_refusal(channel)
        if reason is not None:
            return reason
        return ThreadArchiveService.refusal(channel, turn_id)

    @staticmethod
    def idle_days() -> int | None:
        raw = Setting.get_value(Setting.AUTO_ARCHIVE_DAYS)
        if raw is None:
            return None
        try:
            return int(raw)
        except ValueError:
            logger.warning("[ARCHIVE] Ignoring non-numeric %s value %r", Setting.AUTO_ARCHIVE_DAYS, raw)
            return None

    @staticmethod
    def set_idle_days(days: int | None) -> None:
        if days is None:
            Setting.delete_key(Setting.AUTO_ARCHIVE_DAYS)
        else:
            Setting.set(
                Setting.AUTO_ARCHIVE_DAYS, str(days), "int",
                "Days a thread stays idle before Chalie archives it; no row = never",
            )

    def run(self) -> AutoArchiveResult:
        days = self.idle_days()
        if days is None:
            return AutoArchiveResult(days=None, archived=0)
        archived = 0
        for channel, turn_id, _user_id in Thread.idle_candidates(timedelta(days=days), thread_list_channels()):
            if self.archive_refusal(channel, turn_id) is not None:
                continue
            if Thread.set_archived(channel, turn_id, True):
                archived += 1
        return AutoArchiveResult(days=days, archived=archived)
