from __future__ import annotations

import logging
from collections.abc import Callable, Sequence
from datetime import datetime, timezone
from typing import TYPE_CHECKING, TypeVar

from exceptions import ContextLimit
from models.machine_state import MachineStateRow
from models.turn_execution import TurnExecution

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor
    from services.processor_config import ProcessorConfig

_ROW_TIME = "%Y-%m-%d %H:%M:%S"

_Item = TypeVar("_Item")

logger = logging.getLogger(__name__)


def row_stamp(moment: datetime) -> str:
    return moment.astimezone(timezone.utc).strftime(_ROW_TIME)


class BackgroundThread:
    """The thread a background job runs its agent turns on; kept across runs when given a key."""

    def __init__(
        self,
        config: Callable[[], ProcessorConfig],
        log: str,
        source: str,
        turn_key: str | None = None,
    ) -> None:
        self._config = config
        self._log = log
        self._source = source
        self._turn_key = turn_key

    def run(self, text: str, *, metadata: dict[str, object] | None = None) -> MessageProcessor:
        from controllers.message_processor import MessageProcessor

        turn_id = self._load_turn_id()
        mp = MessageProcessor.process(
            self._config(),
            text,
            metadata,
            turn_id=turn_id if turn_id is not None else -1,
        )
        mp.result()
        if self._turn_key is not None and turn_id is None:
            MachineStateRow.store(
                self._config().user_id,
                key=self._turn_key, value=str(mp.turn_id), source=self._source,
            )
        return mp

    def completed(self, mp: MessageProcessor, label: str) -> bool:
        crash = mp.crash_exception
        if crash is not None:
            logger.error("%s %s crashed: %s: %s", self._log, label, type(crash).__name__, crash)
            return False
        execution = mp.turn_execution_service.latest_for_turn()
        state = execution.state if execution is not None else "no execution row"
        if state != TurnExecution.COMPLETED:
            logger.error("%s %s ended in turn state %s", self._log, label, state)
            return False
        return True

    def run_halving(
        self,
        items: Sequence[_Item],
        render: Callable[[Sequence[_Item]], str],
        label: str,
        describe: Callable[[_Item], str],
        settled: Callable[[Sequence[_Item]], None] | None = None,
    ) -> bool:
        mp = self.run(render(items))
        if isinstance(mp.crash_exception, ContextLimit):
            if len(items) == 1:
                logger.error(
                    "%s %s is over the context window on its own — skipped",
                    self._log, describe(items[0]),
                )
                if settled is not None:
                    settled(items)
                return True
            mid = len(items) // 2
            return self.run_halving(
                items[:mid], render, f"{label} left", describe, settled,
            ) and self.run_halving(
                items[mid:], render, f"{label} right", describe, settled,
            )
        if not self.completed(mp, label):
            return False
        if settled is not None:
            settled(items)
        return True

    def _load_turn_id(self) -> int | None:
        if self._turn_key is None:
            return None
        row = MachineStateRow.newest_active_by_key(self._config().user_id, self._turn_key)
        if row is None or not row.value:
            return None
        try:
            return int(row.value)
        except (TypeError, ValueError):
            logger.error(
                "%s turn_id %r is not a number — starting a fresh thread", self._log, row.value,
            )
            return None
