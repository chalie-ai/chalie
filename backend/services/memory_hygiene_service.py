from __future__ import annotations

import logging
from collections.abc import Sequence
from datetime import datetime, timedelta, timezone, tzinfo

from configs.channels.memory_hygiene import MemoryHygieneConfig
from configs.enums.channels import Channel
from models.machine_state import MachineStateRow
from models.memory import MemoryChange, MemoryRow
from models.transcript import Transcript
from services.background_turn import BackgroundThread, row_stamp
from services.locale_service import get_timezone, to_local
from services.user_synthesis_generator import UserSynthesisGenerator
from services.time_utils import PARSE_SENTINEL, parse_utc, utc_now

_HYGIENE_HOUR = 4
_GRACE = timedelta(minutes=5)
_CRASH_BACKOFF = timedelta(hours=1)

_LOG = "[MEMORY HYGIENE]"

_SOURCE = "memory_hygiene_job"
_TURN_ID_KEY = "memory_hygiene:turn_id"
_COVERED_KEY = "memory_hygiene:covered_until"
_TIDIED_KEY = "memory_hygiene:tidied_until"

logger = logging.getLogger(__name__)


class MemoryHygieneService:
    """Nightly driver: tidy the memories the window changed, then rebuild the user profile."""

    def __init__(self, user_id: int) -> None:
        self._user_id = user_id
        self._config = MemoryHygieneConfig(user_id)
        self._thread = BackgroundThread(lambda: self._config, _LOG, _SOURCE, _TURN_ID_KEY)
        self._retry_at: datetime | None = None

    def due(self) -> bool:
        return not isinstance(self._pending(), str)

    def tick(self) -> str:
        windows = self._pending()
        if isinstance(windows, str):
            return windows
        total = len(windows)
        covered = 0
        for index, (window_start, window_end) in enumerate(windows, start=1):
            try:
                failure = self._run_window(window_start, window_end)
            except Exception as exc:
                logger.exception("%s window %s→%s raised", _LOG, row_stamp(window_start), row_stamp(window_end))
                failure = f"{type(exc).__name__}: {exc}"
            if failure is not None:
                return self._back_off(
                    f"{failure} in window {index}/{total} "
                    f"{row_stamp(window_start)}→{row_stamp(window_end)}"
                )
            covered += 1
        return f"windows={covered}/{total}"

    def _run_window(self, window_start: datetime, window_end: datetime) -> str | None:
        tidied_from = self._stored(_TIDIED_KEY) or window_start
        cut = utc_now()
        changed = MemoryRow.changed_between(self._user_id, row_stamp(tidied_from), row_stamp(cut))
        if changed and not self._tidy(window_start, window_end, changed):
            return "hygiene failed"
        self._store(_TIDIED_KEY, cut)
        if not UserSynthesisGenerator(self._user_id).rebuild(tidied_from):
            return "profile failed"
        self._store(_COVERED_KEY, window_end)
        return None

    def _tidy(
        self,
        window_start: datetime,
        window_end: datetime,
        changed: list[MemoryChange],
    ) -> bool:
        return self._thread.run_halving(
            changed,
            lambda part: render_listing(to_local(window_start, self._user_id), to_local(window_end, self._user_id), part),
            "hygiene turn",
            lambda memory: f"memory {memory.id}",
        )

    def _store(self, key: str, moment: datetime) -> None:
        MachineStateRow.store(
            self._user_id,
            key=key,
            value=moment.astimezone(timezone.utc).isoformat(),
            source=_SOURCE,
        )

    def _stored(self, key: str) -> datetime | None:
        row = MachineStateRow.newest_active_by_key(self._user_id, key)
        if row is None or not row.value:
            return None
        moment = parse_utc(row.value)
        if moment == PARSE_SENTINEL:
            logger.error("%s %s %r is unreadable", _LOG, key, row.value)
            return None
        return moment

    def _back_off(self, status: str) -> str:
        self._retry_at = utc_now() + _CRASH_BACKOFF
        logger.error("%s %s — coverage unchanged, retrying in one hour", _LOG, status)
        return status

    def _pending(self) -> "list[tuple[datetime, datetime]] | str":
        if self._retry_at is not None:
            if utc_now() < self._retry_at:
                return "backing off after a failed tick"
            self._retry_at = None
        covered = self._covered_end()
        if isinstance(covered, str):
            return covered
        windows = pending_windows(covered, utc_now(), get_timezone(self._user_id))
        if not windows:
            return "no pending windows"
        return windows

    def _covered_end(self) -> "datetime | str":
        covered = self._stored(_COVERED_KEY)
        if covered is not None:
            return covered

        previous = Transcript.newest_of_role("memory_hygiene", self._user_id)
        if previous is not None:
            bounds = parse_window_bounds(str(previous.content or ""))
            if bounds is not None:
                return bounds[1]
            logger.error("%s newest hygiene row carries no readable window line", _LOG)

        oldest = Transcript.oldest_in_channel(Channel.USER.value, self._user_id)
        if oldest is None:
            return "no history to cover"
        created = parse_utc(str(oldest.created_at or ""))
        if created == PARSE_SENTINEL:
            logger.error(
                "%s oldest chat row created_at %r is unreadable", _LOG, oldest.created_at
            )
            return "corrupt chat timestamps"
        return created


def _next_boundary_after(instant: datetime, tz: tzinfo) -> datetime:
    local = instant.astimezone(tz)
    candidate = datetime(
        local.year, local.month, local.day, _HYGIENE_HOUR, 0, 0, tzinfo=tz
    )
    if candidate <= local:
        candidate += timedelta(days=1)
    return candidate.astimezone(timezone.utc)


def pending_windows(
    covered_end: datetime,
    now_utc: datetime,
    tz: tzinfo,
) -> list[tuple[datetime, datetime]]:
    if covered_end.tzinfo is None:
        covered_end = covered_end.replace(tzinfo=timezone.utc)

    windows: list[tuple[datetime, datetime]] = []
    window_start = covered_end
    boundary = _next_boundary_after(covered_end, tz)

    while now_utc >= boundary + _GRACE:
        windows.append((window_start, boundary))
        window_start = boundary
        boundary = _next_boundary_after(boundary, tz)

    return windows


def render_listing(
    window_start: datetime,
    window_end: datetime,
    changed: Sequence[MemoryChange],
) -> str:
    lines = [f"window: {window_start.isoformat()} → {window_end.isoformat()}", ""]
    for memory in changed:
        lines.append(f"#{memory.id} ({memory.happened_on}) {memory.line}")
        lines.append(f"keywords: {', '.join(memory.keywords)}")
        lines.append(memory.body)
        lines.append("")
    return "\n".join(lines)


def parse_window_bounds(content: str) -> tuple[datetime, datetime] | None:
    for line in content.splitlines():
        stripped = line.strip()
        if stripped.startswith("window: "):
            parts = stripped[len("window: "):].split(" → ")
            if len(parts) != 2:
                return None
            start = parse_utc(parts[0])
            end = parse_utc(parts[1])
            if start == PARSE_SENTINEL or end == PARSE_SENTINEL:
                return None
            return (start, end)
    return None
