from __future__ import annotations

import logging
import threading
from typing import cast

from configs.channels import ScheduledConfig
from configs.enums.channels import Channel
from cron.base import ScheduledJob
from exceptions import ThreadArchived
from models.scheduled_item import ScheduledItem
from models.user import User
from services.cron_schedule import matches
from services.time_utils import utc_now

logger = logging.getLogger(__name__)

LOG_PREFIX = "[SCHEDULER]"

_SCHEDULED_WORK_THREAD_PREFIX = "scheduled-work"


class ScheduledItemsDispatcherJob(ScheduledJob):
    """Minute-aligned cron job that polls ``scheduled_items`` and fires matches."""

    name = "scheduled_items"

    def _run(self) -> str:
        now = utc_now()
        rows = ScheduledItem.due_at(now.isoformat())

        fired = 0
        checked = 0
        for row in rows:
            user = User.get(cast(int, row["user_id"]))
            if user is None or not user.active:
                continue
            checked += 1
            if matches(
                now,
                cast(str, row["cron_minute"]),
                cast(str, row["cron_hour"]),
                cast(str, row["cron_dom"]),
                cast(str, row["cron_month"]),
                cast(str, row["cron_dow"]),
                user_id=cast(int, row["user_id"]),
            ):
                if self._fire_item(cast(int, row["user_id"]), cast(int, row["id"]), cast(str, row["message"])):
                    fired += 1

        return f"fired {fired} of {checked} due row(s)"

    def _fire_item(self, user_id: int, item_id: int, message: str) -> bool:
        if not message or not message.strip():
            logger.warning(f"{LOG_PREFIX} Skipping item '{item_id}' — empty message")
            return False

        threading.Thread(
            target=self._fire_scheduled_prompt,
            args=(user_id, item_id, message),
            daemon=True,
            name=f"{_SCHEDULED_WORK_THREAD_PREFIX}-{item_id}",
        ).start()
        return True

    def _fire_scheduled_prompt(self, user_id: int, item_id: int, message: str) -> None:
        from controllers.message_processor import MessageProcessor  # noqa: PLC0415

        try:
            opened = MessageProcessor.deliver(
                ScheduledConfig(user_id), message, role=Channel.SCHEDULE.value, thread_id=item_id,
            )
        except ThreadArchived:
            logger.info(f"{LOG_PREFIX} Skipped schedule {item_id}: its thread is archived")
            return
        if opened is None:
            logger.info(f"{LOG_PREFIX} Queued schedule {item_id}: its thread is busy or Chalie is locked")
            return
        logger.info(f"{LOG_PREFIX} Fired scheduled prompt on turn {item_id}: {message[:80]}")
