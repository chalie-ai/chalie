from __future__ import annotations

import logging
from collections.abc import Sequence
from datetime import datetime

from configs.channels.memory_capture import MemoryCaptureConfig
from configs.enums.channels import Channel
from exceptions import ProviderError
from models.machine_state import MachineStateRow
from models.plan_task import PLAN_NUDGE
from models.transcript import Transcript
from services.background_turn import BackgroundThread, row_stamp
from services.provider_cache_service import ProviderCacheService
from services.provider_db_service import ProviderDbService

_LOG = "[MEMORY CAPTURE]"

_SOURCE = "memory_capture_job"

_TURN_ID_KEY = "memory_capture:turn_id"
_THROUGH_KEY = "memory_capture:through_id"

_WINDOW_CHUNK_DIVISOR = 2

_PERSON = "Person"
_CHALIE = "Chalie"

logger = logging.getLogger(__name__)

_THREAD = BackgroundThread(MemoryCaptureConfig, _LOG, _SOURCE, _TURN_ID_KEY)


def _text(row: "dict[str, object]", column: str) -> str:
    return str(row.get(column) or "")


def _speaker(row: "dict[str, object]", nudge: str) -> str | None:
    content = _text(row, "content")
    if not content.strip():
        return None
    role = _text(row, "role")
    if role == "user" and row.get("tool_call_id") is None and content != nudge:
        return _PERSON
    if role == "assistant" and row.get("settled") == 1:
        return _CHALIE
    return None


class MemoryCaptureService:
    """Nightly capture driver: one day of chat in, the memories the turns missed out."""

    def capture(self, window_start: datetime, window_end: datetime) -> bool:
        blocks = self._blocks(window_start, window_end)
        if not blocks:
            logger.info(
                "%s nothing to capture between %s and %s",
                _LOG, row_stamp(window_start), row_stamp(window_end),
            )
            return True
        budget = self._budget()
        if budget is None:
            return False
        chunks = self._chunks(blocks, budget)
        logger.info(
            "%s %s block(s) of %s→%s captured in %s chunk(s)",
            _LOG, len(blocks), row_stamp(window_start), row_stamp(window_end), len(chunks),
        )
        for number, chunk in enumerate(chunks, start=1):
            if not self._run_chunk(chunk, f"chunk {number}/{len(chunks)}"):
                logger.error(
                    "%s chunk %s/%s of %s→%s failed — the rest is left uncaptured",
                    _LOG, number, len(chunks), row_stamp(window_start), row_stamp(window_end),
                )
                return False
        return True

    @staticmethod
    def _blocks(window_start: datetime, window_end: datetime) -> "list[tuple[int, str, str]]":
        through = MemoryCaptureService._through_id()
        rows = (
            Transcript.filter("channel", Channel.USER.value)
            .filter("created_at", row_stamp(window_start), ">=")
            .filter("created_at", row_stamp(window_end), "<")
            .order_by("created_at ASC, id ASC")
            .select("id", "created_at", "role", "content", "tool_call_id", "settled")
        )
        blocks: "list[tuple[int, str, str]]" = []
        for row in rows:
            row_id = int(str(row.get("id")))
            speaker = _speaker(row, PLAN_NUDGE)
            if speaker is None or row_id <= through:
                continue
            created_at = _text(row, "created_at")
            blocks.append((row_id, created_at, f"{created_at} {speaker}: {_text(row, 'content')}"))
        return blocks

    @staticmethod
    def _through_id() -> int:
        row = MachineStateRow.newest_active_by_key(_THROUGH_KEY)
        if row is None or not row.value:
            return 0
        try:
            return int(row.value)
        except (TypeError, ValueError):
            logger.error("%s through_id %r is not a number — reading from the window start", _LOG, row.value)
            return 0

    @staticmethod
    def _advance(chunk: "Sequence[tuple[int, str, str]]") -> None:
        MachineStateRow.store(key=_THROUGH_KEY, value=str(chunk[-1][0]), source=_SOURCE)

    @staticmethod
    def _budget() -> int | None:
        config = dict(ProviderCacheService.chat_provider(None))
        try:
            window = ProviderDbService().pin_context_window(config)
        except ProviderError as exc:
            logger.error("%s cannot learn the chat context window: %s", _LOG, exc)
            return None
        return window // _WINDOW_CHUNK_DIVISOR

    @staticmethod
    def _chunks(blocks: "list[tuple[int, str, str]]", budget: int) -> "list[list[tuple[int, str, str]]]":
        chunks: "list[list[tuple[int, str, str]]]" = []
        current: "list[tuple[int, str, str]]" = []
        size = 0
        for block in blocks:
            span = len(block[2]) + (1 if current else 0)
            if current and size + span > budget:
                chunks.append(current)
                current, size = [], 0
                span = len(block[2])
            current.append(block)
            size += span
        if current:
            chunks.append(current)
        return chunks

    def _run_chunk(self, chunk: "list[tuple[int, str, str]]", label: str) -> bool:
        return _THREAD.run_halving(
            chunk,
            lambda part: "\n".join(block for _, _, block in part),
            label,
            lambda block: f"the block at {block[1]}",
            self._advance,
        )
