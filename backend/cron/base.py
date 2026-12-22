from __future__ import annotations

import logging
import threading
from datetime import datetime, timedelta
from typing import Protocol, runtime_checkable

from contracts.constants.auth import MASTER_USER_ID
from services.cron_schedule import matches
from services.durable_timestamp import DurableTimestamp
from services.local_settings_service import LocalSettingsService
from services.time_utils import parse_utc, utc_now

logger = logging.getLogger(__name__)


def llm_provider_configured() -> bool:
    from services.provider_cache_service import ProviderCacheService  # noqa: PLC0415

    return (
        bool(ProviderCacheService.get_selected_provider())
        or bool(ProviderCacheService.get_providers())
    )


@runtime_checkable
class ScheduledJobProtocol(Protocol):
    """Duck-type the cron runner uses to iterate the job registry."""

    def should_run(self) -> bool: ...

    def execute(self) -> None: ...


class ScheduledJob:
    """Concrete base for every cron job; never registered directly."""

    name: str = ""
    switch: str = ""
    minute: str = "*"
    hour: str = "*"
    dom: str = "*"
    month: str = "*"
    dow: str = "*"

    def __init__(self) -> None:
        self._lock = threading.Lock()

    def should_run(self) -> bool:
        """Invoked by cron.runner._poll_and_dispatch on each minute poll."""
        return LocalSettingsService.enabled(self.switch) and matches(
            utc_now(), self.minute, self.hour, self.dom, self.month, self.dow,
            user_id=MASTER_USER_ID,
        )

    def execute(self) -> None:
        """Invoked by cron.runner._poll_and_dispatch once should_run passes."""
        logger.info("[CRON] %s: %s", self.name, self._run())

    def _run(self) -> str:
        """Invoked by ScheduledJob.execute once the cron gate passes."""
        raise NotImplementedError


class IdleGatedJob(ScheduledJob):
    """Minute-aligned job that self-throttles via idle-window + min-interval gates."""

    idle_window: timedelta = timedelta(minutes=30)
    min_interval: timedelta = timedelta(minutes=5)

    def __init__(self) -> None:
        super().__init__()
        self._last_fired: DurableTimestamp | None = None

    def _get_last_fired(self) -> DurableTimestamp:
        if self._last_fired is None:
            self._last_fired = DurableTimestamp(
                memory_key=f"cron:{self.name}:last_fired",
                data_graph_key=f"cron_{self.name}_last_fired",
                source="cron_runner",
                user_id=MASTER_USER_ID,
            )
        return self._last_fired

    def should_run(self) -> bool:
        return (
            super().should_run()
            and self._is_idle()
            and self._interval_elapsed()
        )

    def execute(self) -> None:
        try:
            detail = self._run()
            logger.info("[CRON] %s: %s", self.name, detail)
        finally:
            self._persist_fired(utc_now())

    def _is_idle(self) -> bool:
        from models.transcript import Transcript  # noqa: PLC0415

        last_msg_raw = Transcript.last_user_message_at()
        last_msg = parse_utc(last_msg_raw) if last_msg_raw else None
        now = utc_now()

        if last_msg is not None and now - last_msg < self.idle_window:
            return False
        return True

    def _interval_elapsed(self) -> bool:
        now = utc_now()
        last = self._get_last_fired().load()
        if last is None:
            return True
        return now - last >= self.min_interval

    def _persist_fired(self, when: datetime) -> None:
        self._get_last_fired().persist(when)
