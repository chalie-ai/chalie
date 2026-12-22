from __future__ import annotations

import logging
import sqlite3
from abc import ABC, abstractmethod
from datetime import datetime, timedelta, timezone
from typing import TYPE_CHECKING, ClassVar, TypeVar
from typing import cast

from abilities._ability import Ability
from abilities._result import ToolResult
from contracts.params.review_window_params_bag import ReviewWindowParamsBag
from services.time_formatter_service import TimeFormatterService
from services.time_utils import parse_utc

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

logger = logging.getLogger(__name__)

TBag = TypeVar("TBag", bound=ReviewWindowParamsBag)

_PARSE_UTC_SENTINEL = datetime.min.replace(tzinfo=timezone.utc)

_ISO_HINT = "use an ISO timestamp, e.g. 2026-04-07T14:30:00+00:00"


class ReviewWindowAbility(Ability[TBag], ABC):
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": ("date_time",)}

    def run(self, params: TBag) -> ToolResult:
        date_time = params.date_time.strip()
        if not date_time:
            return ToolResult.err(
                "A date_time anchor is required.",
                code="missing-params",
                hint=_ISO_HINT,
            )

        buffer = self._buffer(params)

        anchor = parse_utc(date_time)
        if anchor == _PARSE_UTC_SENTINEL:
            return ToolResult.err(
                f"Could not understand the timestamp {date_time!r}.",
                code="invalid-time",
                hint=_ISO_HINT,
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

    def _ts(self, created_at: object) -> str:
        return TimeFormatterService.local(cast("str | None", created_at), cast("MessageProcessor", self.mp).config.user_id, fmt="%Y-%m-%d %H:%M:%S") \
            or str(created_at or "")[:19]
