from __future__ import annotations

import logging
from datetime import datetime, timezone
from typing import TYPE_CHECKING

from configs.enums.channels import Channel
from exceptions import ContextLimit, ProviderError
from models.machine_state import MachineStateRow
from models.transcript import Transcript
from models.turn_execution import TurnExecution
from services.provider_cache_service import ProviderCacheService
from services.provider_db_service import ProviderDbService

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

_LOG = "[MEMORY CAPTURE]"

_SOURCE = "memory_capture_job"

_TURN_ID_KEY = "memory_capture:turn_id"
_THROUGH_KEY = "memory_capture:through_id"

_ROW_TIME = "%Y-%m-%d %H:%M:%S"

_WINDOW_CHUNK_DIVISOR = 2

_PERSON = "Person"
_CHALIE = "Chalie"

logger = logging.getLogger(__name__)


def _stamp(moment: datetime) -> str:
    return moment.astimezone(timezone.utc).strftime(_ROW_TIME)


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


def turn_completed(mp: "MessageProcessor", label: str) -> bool:
    crash = mp.crash_exception
    if crash is not None:
        logger.error("%s %s crashed: %s: %s", _LOG, label, type(crash).__name__, crash)
        return False
    execution = mp.turn_execution_service.latest_for_turn()
    state = execution.state if execution is not None else "no execution row"
    if state != TurnExecution.COMPLETED:
        logger.error("%s %s ended in turn state %s", _LOG, label, state)
        return False
    return True


class MemoryCaptureService:
    """Nightly capture driver: one day of chat in, the memories the turns missed out."""

    def capture(self, window_start: datetime, window_end: datetime) -> bool:
        blocks = self._blocks(window_start, window_end)
        if not blocks:
            logger.info(
                "%s nothing to capture between %s and %s",
                _LOG, _stamp(window_start), _stamp(window_end),
            )
            return True
        budget = self._budget()
        if budget is None:
            return False
        chunks = self._chunks(blocks, budget)
        logger.info(
            "%s %s block(s) of %s→%s captured in %s chunk(s)",
            _LOG, len(blocks), _stamp(window_start), _stamp(window_end), len(chunks),
        )
        for number, chunk in enumerate(chunks, start=1):
            if not self._run_chunk(chunk, f"chunk {number}/{len(chunks)}"):
                logger.error(
                    "%s chunk %s/%s of %s→%s failed — the rest is left uncaptured",
                    _LOG, number, len(chunks), _stamp(window_start), _stamp(window_end),
                )
                return False
        return True

    @staticmethod
    def _blocks(window_start: datetime, window_end: datetime) -> "list[tuple[int, str, str]]":
        from controllers.message_processor import _PLAN_NUDGE

        through = MemoryCaptureService._through_id()
        rows = (
            Transcript.filter("channel", Channel.USER.value)
            .filter("created_at", _stamp(window_start), ">=")
            .filter("created_at", _stamp(window_end), "<")
            .order_by("created_at ASC, id ASC")
            .select("id", "created_at", "role", "content", "tool_call_id", "settled")
        )
        blocks: "list[tuple[int, str, str]]" = []
        for row in rows:
            row_id = int(str(row.get("id")))
            speaker = _speaker(row, _PLAN_NUDGE)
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
    def _advance(chunk: "list[tuple[int, str, str]]") -> None:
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
        mp = self._run_turn("\n".join(block for _, _, block in chunk))
        if isinstance(mp.crash_exception, ContextLimit):
            if len(chunk) == 1:
                logger.error(
                    "%s the block at %s is over the context window on its own — skipped",
                    _LOG, chunk[0][1],
                )
                self._advance(chunk)
                return True
            mid = len(chunk) // 2
            return (
                self._run_chunk(chunk[:mid], f"{label} left")
                and self._run_chunk(chunk[mid:], f"{label} right")
            )
        if not turn_completed(mp, label):
            return False
        self._advance(chunk)
        return True

    def _run_turn(self, chunk: str) -> "MessageProcessor":
        from configs.channels.memory_capture import MemoryCaptureConfig
        from controllers.message_processor import MessageProcessor

        turn_id = self._load_turn_id()
        mp = MessageProcessor.process(
            MemoryCaptureConfig(),
            chunk,
            turn_id=turn_id if turn_id is not None else -1,
        )
        mp.result()
        if turn_id is None:
            MachineStateRow.store(
                key=_TURN_ID_KEY,
                value=str(mp.turn_id),
                source=_SOURCE,
            )
        return mp

    @staticmethod
    def _load_turn_id() -> int | None:
        row = MachineStateRow.newest_active_by_key(_TURN_ID_KEY)
        if row is None or not row.value:
            return None
        try:
            return int(row.value)
        except (TypeError, ValueError):
            logger.error(
                "%s turn_id %r is not a number — starting a fresh thread",
                _LOG, row.value,
            )
            return None
