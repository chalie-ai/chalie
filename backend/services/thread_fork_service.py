from __future__ import annotations

import logging
from collections.abc import Callable
from dataclasses import dataclass
from typing import ClassVar

from models.thread import Thread
from models.transcript import Transcript
from models.turn_execution import TurnExecution
from services.database import Database

logger = logging.getLogger(__name__)


@dataclass(frozen=True)
class ThreadForkResult:
    """The thread a fork made: its ``threads`` row and its turn number."""

    id: int
    turn_id: int


class ThreadForkService:
    """Copies one thread's transcript into a fresh thread of its own."""

    SUFFIX: ClassVar[str] = " (fork)"

    @staticmethod
    def copy(channel: str, turn_id: int, guard: Callable[[str, int], Thread]) -> ThreadForkResult:
        with Database.transaction():
            thread = guard(channel, turn_id)
            execution = TurnExecution.open_turn(channel, turn_id)
            into = Transcript.next_turn_id(None, channel)
            row_id = Thread.ensure(channel, into, thread.user_id)
            row_count = Transcript.copy_turn(
                channel,
                thread.turn_id,
                into,
                row_id,
                through_id=execution.input_id if execution is not None else None,
            )
            Thread.filter("id", row_id).update(
                summary=ThreadForkService._summary(thread),
                project_id=thread.project_id,
                provider_id=thread.provider_id,
                thinking_level=thread.thinking_level,
                read_row_id=Transcript.last_id(channel, into) or 0,
            )
        logger.info(
            "[THREAD FORK] channel=%s from=%d into=%d rows=%d", channel, turn_id, into, row_count
        )
        return ThreadForkResult(id=row_id, turn_id=into)

    @staticmethod
    def _summary(thread: Thread) -> str | None:
        if thread.summary is None:
            return None
        base = thread.summary
        while base.endswith(ThreadForkService.SUFFIX):
            base = base[: -len(ThreadForkService.SUFFIX)]
        return f"{base}{ThreadForkService.SUFFIX}"
