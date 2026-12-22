from __future__ import annotations

import logging
from datetime import datetime
from typing import TYPE_CHECKING, cast

from models.llm_call_log import LlmCallLog
from services.database import Database
from services.locale_service import format_date, get_timezone
from services.time_utils import parse_utc, utc_now

if TYPE_CHECKING:
    from typing import Callable

    from services.provider_api import ProviderApiResponse

logger = logging.getLogger(__name__)

_WINDOW_OFFSETS = {
    'hour':     '-1 hour',
    'day':      '-1 day',
    'week':     '-7 days',
    'month':    '-30 days',
    'lifetime': None,
}

VALID_WINDOWS = frozenset(_WINDOW_OFFSETS)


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
        bucket_fmt = "%Y-%m-%dT%H:00:00" if window in ('hour', 'day') else "%Y-%m-%d"
        entries = LlmLogService._usage_buckets(bucket_fmt, _WINDOW_OFFSETS[window], user_id, all_accounts, local_now)
        return {
            'generated_at': local_now.isoformat(),
            'window': window,
            'summary': LlmLogService._summarize(entries, user_id, all_accounts, local_now),
            'entries': entries,
        }

    @staticmethod
    def _usage_buckets(
        bucket_fmt: str, offset: str | None, user_id: int | None, all_accounts: bool, local_now: datetime,
    ) -> list[dict[str, object]]:
        conditions: list[str] = []
        params: list[object] = []
        if offset is not None:
            conditions.append("created_at >= datetime('now', ?)")
            params.append(offset)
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
            bucket = parse_utc(cast(str, row["slot"])).astimezone(local_now.tzinfo).strftime(bucket_fmt)
            model = cast(str, row["model"])
            entry = totals.setdefault((bucket, model), {"model": model, "tokens_input": 0, "tokens_output": 0, "tokens_cache": 0})
            entry["tokens_input"] = cast(int, entry["tokens_input"]) + int(row["tokens_input"])
            entry["tokens_output"] = cast(int, entry["tokens_output"]) + int(row["tokens_output"])
            entry["tokens_cache"] = cast(int, entry["tokens_cache"]) + int(row["tokens_cache"])
        entries: list[dict[str, object]] = [
            {"bucket": bucket, **entry} for (bucket, _model), entry in totals.items()
        ]
        entries.sort(key=lambda e: cast(str, e["bucket"]), reverse=True)
        return entries

    @staticmethod
    def _tokens_today(user_id: int | None, all_accounts: bool, local_now: datetime) -> int:
        midnight = local_now.replace(hour=0, minute=0, second=0, microsecond=0, fold=0)
        conditions = ["created_at >= ?"]
        params: list[object] = [format_date(midnight, "%Y-%m-%d %H:%M:%S")]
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
