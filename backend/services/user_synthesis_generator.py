from __future__ import annotations

import logging
from datetime import datetime, timezone
from typing import TYPE_CHECKING

from exceptions import ContextLimit
from models.machine_state import MachineStateRow
from models.memory import MemoryChange, MemoryRow
from models.user_synthesis import UserSynthesisRow
from services.memory_capture_service import turn_completed
from services.time_utils import PARSE_SENTINEL, parse_utc, utc_now

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

_LOG = "[USER SYNTHESIS]"

_SOURCE = "user_synthesis_job"

_PROFILED_KEY = "user_synthesis:profiled_until"

_ROW_TIME = "%Y-%m-%d %H:%M:%S"

logger = logging.getLogger(__name__)


def _stamp(moment: datetime) -> str:
    return moment.astimezone(timezone.utc).strftime(_ROW_TIME)


def render_input(changed: list[MemoryChange]) -> str:
    current = UserSynthesisRow.latest_content() or "(none — this is the first profile)"
    lines = [
        "## Current profile",
        current,
        "",
        "## Memories written or changed since the last rebuild",
        "",
    ]
    for memory in changed:
        lines.append(f"#{memory.id} ({memory.happened_on}) {memory.line}")
        lines.append(f"keywords: {', '.join(memory.keywords)}")
        lines.append(memory.body)
        lines.append("")
    return "\n".join(lines)


class UserSynthesisGenerator:
    """Nightly profile rebuild: one turn over the memories written or changed
    since the last rebuild."""

    def rebuild(self, since: datetime) -> bool:
        cut = utc_now()
        start = self._stored_stamp()
        if start is None:
            self._store(since)
            start = _stamp(since)
        changed = MemoryRow.changed_between(start, _stamp(cut))
        if not changed:
            logger.info("%s nothing written or changed since %s", _LOG, start)
            return True
        if not self._profile(changed):
            return False
        self._store(cut)
        logger.info(
            "%s profiled %s memory(s) from %s to %s",
            _LOG, len(changed), start, _stamp(cut),
        )
        return True

    def _profile(self, changed: list[MemoryChange]) -> bool:
        before = UserSynthesisRow.latest_content()
        mp = self._run_turn(render_input(changed))
        if isinstance(mp.crash_exception, ContextLimit):
            if len(changed) == 1:
                logger.error(
                    "%s memory %s is over the context window on its own — skipped",
                    _LOG, changed[0].id,
                )
                return True
            mid = len(changed) // 2
            return self._profile(changed[:mid]) and self._profile(changed[mid:])
        if not turn_completed(mp, "profile turn"):
            return False
        if UserSynthesisRow.latest_content() == before:
            logger.warning(
                "%s profile turn over %s memory(s) completed without saving a new profile",
                _LOG, len(changed),
            )
        return True

    def _run_turn(self, listing: str) -> "MessageProcessor":
        from configs.channels.user_synthesis import UserSynthesisConfig
        from controllers.message_processor import MessageProcessor

        mp: MessageProcessor = MessageProcessor.process(
            UserSynthesisConfig(), raw_input=listing
        )
        mp.result()
        return mp

    @staticmethod
    def _store(moment: datetime) -> None:
        MachineStateRow.store(
            key=_PROFILED_KEY,
            value=moment.astimezone(timezone.utc).isoformat(),
            source=_SOURCE,
        )

    @staticmethod
    def _stored_stamp() -> str | None:
        row = MachineStateRow.newest_active_by_key(_PROFILED_KEY)
        if row is None or not row.value:
            return None
        moment = parse_utc(row.value)
        if moment == PARSE_SENTINEL:
            logger.error(
                "%s %s %r is unreadable — profiling from this run's start",
                _LOG, _PROFILED_KEY, row.value,
            )
            return None
        return _stamp(moment)
