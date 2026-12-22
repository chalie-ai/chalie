from __future__ import annotations

import logging
from datetime import datetime, timedelta, timezone
from typing import TYPE_CHECKING, cast

from models.llm_call_log import LlmCallLog
from services.database import Database
from services.locale_service import format_date, get_timezone
from services.time_utils import parse_utc, utc_now

if TYPE_CHECKING:
    from typing import Callable

    from services.provider_api import ProviderApiResponse

logger = logging.getLogger(__name__)

_WINDOW_PERIODS = {'day': 24, 'week': 7, 'month': 30}

VALID_WINDOWS = frozenset((*_WINDOW_PERIODS, 'hour', 'lifetime'))


class LlmLogService:
    """Counts tokens in, out and cached for every LLM call and reports usage."""

    @staticmethod
    def record(response: ProviderApiResponse, *, user_id: int | None) -> None:
        try:
            LlmCallLog(
                user_id=user_id,
                provider=response.provider or '',
                model=response.model,
                tokens_input=(response.tokens_input or 0) + (response.tokens_cache_create or 0),
                tokens_output=response.tokens_output or 0,
                tokens_cache=response.tokens_cache_read or 0,
            ).save()
        except Exception:
            logger.exception("[LLM_LOG] failed to count a call for %s", response.model)

    @staticmethod
    def token_usage(window: str, viewer_id: int, user_id: int | None = None, all_accounts: bool = False) -> dict[str, object]:
        local_now = utc_now().astimezone(get_timezone(viewer_id))
        cutoff, periods = LlmLogService._window_periods(window, local_now)
        entries = LlmLogService._usage_buckets(window in ('hour', 'day'), cutoff, user_id, all_accounts, local_now)
        if not periods:
            periods = sorted({cast(str, e['bucket']) for e in entries}, key=datetime.fromisoformat)
        return {
            'generated_at': local_now.isoformat(),
            'window': window,
            'periods': periods,
            'summary': LlmLogService._summarize(entries, user_id, all_accounts, local_now),
            'entries': entries,
        }

    @staticmethod
    def _window_periods(window: str, local_now: datetime) -> tuple[str | None, list[str]]:
        if window == 'lifetime':
            return None, []
        if window == 'hour':
            return format_date(local_now.astimezone(timezone.utc) - timedelta(hours=1), "%Y-%m-%d %H:%M:%S"), []
        count = _WINDOW_PERIODS[window]
        if window == 'day':
            first = LlmLogService._hour_start(local_now) - timedelta(hours=count - 1)
            hours = [first + timedelta(hours=i) for i in range(count)]
            return format_date(first, "%Y-%m-%d %H:%M:%S"), [LlmLogService._bucket(hour, True, local_now) for hour in hours]
        midnight = LlmLogService._local_midnight(local_now)
        days = [midnight - timedelta(days=i) for i in reversed(range(count))]
        return format_date(days[0], "%Y-%m-%d %H:%M:%S"), [LlmLogService._bucket(day, False, local_now) for day in days]

    @staticmethod
    def _local_midnight(local_now: datetime) -> datetime:
        return local_now.replace(hour=0, minute=0, second=0, microsecond=0, fold=0)

    @staticmethod
    def _hour_start(local_now: datetime) -> datetime:
        return local_now.astimezone(timezone.utc) - timedelta(
            minutes=local_now.minute, seconds=local_now.second, microseconds=local_now.microsecond,
        )

    @staticmethod
    def _bucket(moment: datetime, hourly: bool, local_now: datetime) -> str:
        if not hourly:
            return moment.astimezone(local_now.tzinfo).strftime("%Y-%m-%d")
        start = moment - (moment - LlmLogService._hour_start(local_now)) % timedelta(hours=1)
        return start.astimezone(local_now.tzinfo).isoformat()

    @staticmethod
    def _usage_buckets(
        hourly: bool, cutoff: str | None, user_id: int | None, all_accounts: bool, local_now: datetime,
    ) -> list[dict[str, object]]:
        conditions: list[str] = []
        params: list[object] = []
        if cutoff is not None:
            conditions.append("created_at >= ?")
            params.append(cutoff)
        if user_id is not None and not all_accounts:
            conditions.append("user_id = ?")
            params.append(user_id)
        where_sql = f"WHERE {' AND '.join(conditions)}" if conditions else ""
        cursor = Database.conn().execute(
            f"""SELECT
                   datetime(CAST(strftime('%s', created_at) AS INTEGER) / 900 * 900, 'unixepoch') AS slot,
                   model,
                   COALESCE(SUM(tokens_input), 0)  AS tokens_input,
                   COALESCE(SUM(tokens_output), 0) AS tokens_output,
                   COALESCE(SUM(tokens_cache), 0)  AS tokens_cache
               FROM llm_call_log
               {where_sql}
               GROUP BY slot, model""",
            params,
        )
        totals: dict[tuple[str, str], dict[str, object]] = {}
        for row in cursor.fetchall():
            bucket = LlmLogService._bucket(parse_utc(cast(str, row["slot"])), hourly, local_now)
            model = cast(str, row["model"])
            entry = totals.setdefault((bucket, model), {"model": model, "tokens_input": 0, "tokens_output": 0, "tokens_cache": 0})
            entry["tokens_input"] = cast(int, entry["tokens_input"]) + int(row["tokens_input"])
            entry["tokens_output"] = cast(int, entry["tokens_output"]) + int(row["tokens_output"])
            entry["tokens_cache"] = cast(int, entry["tokens_cache"]) + int(row["tokens_cache"])
        entries: list[dict[str, object]] = [
            {"bucket": bucket, **entry} for (bucket, _model), entry in totals.items()
        ]
        entries.sort(key=lambda e: datetime.fromisoformat(cast(str, e["bucket"])), reverse=True)
        return entries

    @staticmethod
    def _tokens_today(user_id: int | None, all_accounts: bool, local_now: datetime) -> int:
        conditions = ["created_at >= ?"]
        params: list[object] = [format_date(LlmLogService._local_midnight(local_now), "%Y-%m-%d %H:%M:%S")]
        if user_id is not None and not all_accounts:
            conditions.append("user_id = ?")
            params.append(user_id)
        row = Database.conn().execute(
            f"""SELECT COALESCE(SUM(tokens_input + tokens_output + tokens_cache), 0) AS total
               FROM llm_call_log
               WHERE {' AND '.join(conditions)}""",
            params,
        ).fetchone()
        return int(row["total"]) if row is not None else 0

    @staticmethod
    def _summarize(entries: list[dict[str, object]], user_id: int | None, all_accounts: bool, local_now: datetime) -> dict[str, object]:
        total_input = sum(cast(int, e['tokens_input']) for e in entries)
        total_output = sum(cast(int, e['tokens_output']) for e in entries)
        total_cache = sum(cast(int, e['tokens_cache']) for e in entries)
        prompt_total = total_input + total_cache

        model_totals: dict[str, int] = {}
        for e in entries:
            m = cast(str, e.get('model') or 'unknown')
            model_totals[m] = model_totals.get(m, 0) + cast(int, e['tokens_input']) + cast(int, e['tokens_output']) + cast(int, e['tokens_cache'])
        most_active_model = max(model_totals, key=cast("Callable[[str], int]", model_totals.get)) if model_totals else None

        return {
            'total_tokens': total_input + total_output + total_cache,
            'cache_hit_pct': round(total_cache / prompt_total * 100, 1) if total_cache else None,
            'tokens_today': LlmLogService._tokens_today(user_id, all_accounts, local_now),
            'most_active_model': most_active_model,
        }
