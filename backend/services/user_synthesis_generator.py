from __future__ import annotations

import logging
from collections.abc import Sequence
from datetime import datetime, timezone

from configs.channels.user_synthesis import UserSynthesisConfig
from models.machine_state import MachineStateRow
from models.memory import MemoryChange, MemoryRow
from models.user_synthesis import UserSynthesisRow
from services.background_turn import BackgroundThread, row_stamp
from services.time_utils import PARSE_SENTINEL, parse_utc, utc_now

_LOG = "[USER SYNTHESIS]"

_SOURCE = "user_synthesis_job"

_PROFILED_KEY = "user_synthesis:profiled_until"

logger = logging.getLogger(__name__)


def render_input(user_id: int, changed: Sequence[MemoryChange]) -> str:
    current = UserSynthesisRow.latest_content(user_id) or "(none — this is the first profile)"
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

    def __init__(self, user_id: int) -> None:
        self._user_id = user_id
        self._config = UserSynthesisConfig(user_id)
        self._thread = BackgroundThread(lambda: self._config, _LOG, _SOURCE)

    def rebuild(self, since: datetime) -> bool:
        cut = utc_now()
        start = self._stored_stamp()
        if start is None:
            self._store(since)
            start = row_stamp(since)
        changed = MemoryRow.changed_between(self._user_id, start, row_stamp(cut))
        if not changed:
            logger.info("%s nothing written or changed since %s", _LOG, start)
            return True
        if not self._profile(changed):
            return False
        self._store(cut)
        logger.info(
            "%s profiled %s memory(s) from %s to %s",
            _LOG, len(changed), start, row_stamp(cut),
        )
        return True

    def _profile(self, changed: list[MemoryChange]) -> bool:
        before = UserSynthesisRow.latest_content(self._user_id)
        ok = self._thread.run_halving(
            changed, lambda part: render_input(self._user_id, part), "profile turn", lambda m: f"memory {m.id}",
        )
        if ok and UserSynthesisRow.latest_content(self._user_id) == before:
            logger.warning(
                "%s profile turn over %s memory(s) completed without saving a new profile",
                _LOG, len(changed),
            )
        return ok

    def _store(self, moment: datetime) -> None:
        MachineStateRow.store(
            self._user_id,
            key=_PROFILED_KEY,
            value=moment.astimezone(timezone.utc).isoformat(),
            source=_SOURCE,
        )

    def _stored_stamp(self) -> str | None:
        row = MachineStateRow.newest_active_by_key(self._user_id, _PROFILED_KEY)
        if row is None or not row.value:
            return None
        moment = parse_utc(row.value)
        if moment == PARSE_SENTINEL:
            logger.error(
                "%s %s %r is unreadable — profiling from this run's start",
                _LOG, _PROFILED_KEY, row.value,
            )
            return None
        return row_stamp(moment)
