from __future__ import annotations

from typing import TYPE_CHECKING, cast

from models.thread import Thread
from models.transcript import Transcript
from models.turn_execution import TurnExecution
from models.turn_signal import TurnSignal

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor
    from models.query import Query

_NO_CEILING = 9223372036854775807


class TranscriptService:
    """Transcript access for one turn — every method reads its channel/turn/
    row identity off ``self.mp`` rather than taking it as an argument."""

    def __init__(self, mp: MessageProcessor) -> None:
        self.mp = mp

    def read(self) -> list[Transcript]:
        if self.mp.config.suppress_history:
            return []
        watermark = self.mp.compaction_service.watermark()
        rows: list[Transcript] = []
        if self.mp.fork_view:
            ceiling = self.mp.uid if self.mp.uid is not None else _NO_CEILING
            rows = (
                Transcript.filter("channel", self.mp.channel)
                .filter("turn_id", self.mp.history_turn_id)
                .filter("id", watermark, ">")
                .filter("id", ceiling, "<")
                .filter("role", "memory", "!=")
                .order_by("id ASC")
                .get()
            )
        else:
            by_turn: dict[int, list[Transcript]] = {}
            for row in (
                Transcript.filter("channel", self.mp.channel)
                .filter("id", watermark, ">")
                .filter("turn_id", None, "IS NOT")
                .filter("role", "memory", "!=")
                .order_by("id ASC")
                .get()
            ):
                by_turn.setdefault(cast("int", row.to_dict()["turn_id"]), []).append(row)
            for tid, turn_rows in by_turn.items():
                rows.extend(self._settled_history(tid, turn_rows))
        rows = [r for r in rows if r.role != "assistant" or r.content.strip()]
        return rows

    def _settled_history(self, turn_id: int, rows: list[Transcript]) -> list[Transcript]:
        floor = Transcript.settle0(self.mp.channel, turn_id)
        if floor is not None:
            return [r for r in rows if cast("int", r.id) <= floor]
        if turn_id == self.mp.turn_id:
            return []
        if not TurnExecution.drops_orphans(self.mp.channel, turn_id):
            return rows
        return rows[:TurnExecution.cancelled_orphan_cutoff([(r.role, bool(r.joined)) for r in rows])]

    def turn_rows(self) -> list[Transcript]:
        return (
            Transcript.filter("channel", self.mp.channel)
            .filter("turn_id", self.mp.turn_id)
            .order_by("id ASC")
            .get()
        )

    def _exchange_assistant(self) -> Query[Transcript]:
        q = (
            Transcript.filter("channel", self.mp.channel)
            .filter("turn_id", self.mp.turn_id)
            .filter("role", "assistant")
        )
        if self.mp.uid is not None:
            q = q.filter("id", self.mp.uid, ">")
        return q

    def exchange_assistant_rows(self) -> list[Transcript]:
        return self._exchange_assistant().order_by("id ASC").get()

    def anchor_row(self) -> Transcript | None:
        if self.mp.uid is None:
            return None
        return Transcript.filter("id", self.mp.uid).first()

    def allocate_turn(self) -> int:
        requested = self.mp.turn_id
        return Transcript.next_turn_id(requested if requested >= 0 else None, self.mp.channel)

    def turn_exists(self) -> bool:
        return (
            Transcript.filter("channel", self.mp.channel)
            .filter("turn_id", self.mp.turn_id)
            .exists()
        )

    def append_input(
        self, content: str, *, tool_call_id: int | None = None, joined: bool = False,
    ) -> int:
        row_id = self._append(
            content, role=self.mp.config.role,
            tool_call_id=str(tool_call_id) if tool_call_id is not None else None, joined=joined,
        )
        if joined:
            self.mp.push_websocket(TurnSignal.updated(self.mp))
        return row_id

    def append_assistant(self, content: str) -> int:
        row_id = self._append(content, role="assistant")
        self.mp.push_websocket(TurnSignal.updated(self.mp))
        return row_id

    def settle(self, row_id: int) -> None:
        self._exchange_assistant().update(settled=0)
        Transcript.filter("id", row_id).update(settled=1)
        self.mp.push_websocket(TurnSignal.updated(self.mp))

    @classmethod
    def append_settled(cls, channel: str, turn_id: int, user_id: int, content: str) -> int:
        return cls._write(channel, turn_id, user_id, content, role="assistant", settled=1)

    @classmethod
    def _write(
        cls, channel: str, turn_id: int, user_id: int, content: str, *, role: str, settled: int,
        tool_call_id: str | None = None, joined: bool = False,
    ) -> int:
        row = Transcript(
            channel=channel, role=role, content=content,
            turn_id=turn_id,
            thread_id=Thread.ensure(channel, turn_id, user_id),
            settled=settled, xml_migrated=1,
            tool_call_id=tool_call_id, joined=int(joined),
        ).save()
        return cast("int", row.id)

    def _append(
        self, content: str, *, role: str, tool_call_id: str | None = None, joined: bool = False,
    ) -> int:
        return self._write(
            self.mp.channel, self.mp.turn_id, self.mp.config.user_id, content,
            role=role, settled=0, tool_call_id=tool_call_id, joined=joined,
        )
