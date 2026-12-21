from __future__ import annotations

import logging
import re
import sqlite3
from abc import ABC, abstractmethod
from datetime import datetime, timedelta, timezone
from typing import ClassVar, TypeVar
from typing import cast

from abilities._ability import Ability
from abilities._result import ToolResult
from contracts.params.review_window_params_bag import ReviewWindowParamsBag
from services.locale_service import local_now
from services.time_formatter_service import TimeFormatterService
from services.time_utils import parse_utc

logger = logging.getLogger(__name__)

TBag = TypeVar("TBag", bound=ReviewWindowParamsBag)

_PARSE_UTC_SENTINEL = datetime.min.replace(tzinfo=timezone.utc)

_ISO_WITH_OFFSET = re.compile(r"[T ]\d{2}:?\d{2}\S*(?:Z|[+-]\d{2}(?::?\d{2})?)$")


class ReviewWindowAbility(Ability[TBag], ABC):
    """Base for the review tools that return DB rows within ±N minutes of an anchor."""

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": ("date_time",)}

    def run(self, params: TBag) -> ToolResult:
        date_time = params.date_time.strip()
        if not date_time:
            return ToolResult.err(
                "A date_time anchor is required.",
                code="missing-params",
                hint=self._iso_hint(),
            )

        buffer = self._buffer(params)

        anchor = parse_utc(date_time)
        if anchor == _PARSE_UTC_SENTINEL or not _ISO_WITH_OFFSET.search(date_time):
            return ToolResult.err(
                f"The timestamp {date_time!r} is not in the expected format.",
                code="invalid-time",
                hint=self._iso_hint(),
            )

        lo = self._bound(anchor - timedelta(minutes=buffer))
        hi = self._bound(anchor + timedelta(minutes=buffer))

        try:
            records = self._fetch(lo, hi, params)
        except sqlite3.Error as exc:
            logger.error(
                "[%s] window query failed for date_time=%r: %s",
                self.NAME, date_time, exc, exc_info=True,
            )
            return ToolResult.err(
                f"query-failed: {exc}",
                code="query-failed",
                hint="the conversation store could not be read; try again.",
            )

        if not records:
            return ToolResult.no_results(
                hint=self._empty_hint(date_time, buffer),
                anchor=date_time,
                buffer=buffer,
            )

        rows: "list[object]" = [self._row(rec, i) for i, rec in enumerate(records, start=1)]
        return ToolResult.ok(rows, count=len(rows), anchor=date_time, buffer=buffer)

    def _buffer(self, params: TBag) -> int:
        return 5

    def _bound(self, moment: datetime) -> str:
        return moment.isoformat()

    @abstractmethod
    def _fetch(self, lo: str, hi: str, params: TBag) -> "list[dict[str, object]]":
        ...

    @abstractmethod
    def _row(self, rec: "dict[str, object]", ordinal: int) -> "dict[str, object]":
        ...

    def _empty_hint(self, date_time: str, buffer: int) -> str:
        return (
            f"No records found within ±{buffer} minutes of {date_time}. "
            "Try a different timestamp."
        )

    @staticmethod
    def _iso_hint() -> str:
        return (
            "use a full ISO timestamp with a UTC offset, e.g. "
            f"{local_now().isoformat(timespec='seconds')}; "
            "times in results are shown in local time"
        )

    @staticmethod
    def _ts(created_at: object) -> str:
        return TimeFormatterService.local(cast("str | None", created_at), fmt="%Y-%m-%d %H:%M:%S") \
            or str(created_at or "")[:19]
