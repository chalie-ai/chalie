from __future__ import annotations

import logging
from typing import TYPE_CHECKING, cast

from models.thread import Thread
from models.transcript import Transcript
from models.turn_execution import TurnExecution
from models.turn_signal import TurnSignal

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

logger = logging.getLogger(__name__)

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
            channel = self.mp.channel
            in_flight = self.mp.turn_id
            by_turn: dict[int, list[Transcript]] = {}
            for row in (
                Transcript.filter("channel", channel)
                .filter("id", watermark, ">")
                .filter("turn_id", None, "IS NOT")
                .filter("role", "memory", "!=")
                .order_by("id ASC")
                .get()
            ):
                by_turn.setdefault(cast("int", row.to_dict()["turn_id"]), []).append(row)
            for tid, turn_rows in by_turn.items():
                floor = Transcript.settle0(channel, tid)
                if floor is not None:
                    rows.extend(r for r in turn_rows if cast("int", r.id) <= floor)
                elif tid != in_flight:
                    rows.extend(turn_rows[:TurnExecution.cancelled_orphan_cutoff(
                        [(r.role, bool(r.joined)) for r in turn_rows], TurnExecution.latest(channel, tid),
                    )])
        rows = [r for r in rows if r.role != "assistant" or r.content.strip()]
        return rows

    def turn_rows(self) -> list[Transcript]:
        return (
            Transcript.filter("channel", self.mp.channel)
            .filter("turn_id", self.mp.turn_id)
            .order_by("id ASC")
            .get()
        )

    def exchange_assistant_rows(self) -> list[Transcript]:
        q = (
            Transcript.filter("channel", self.mp.channel)
            .filter("turn_id", self.mp.turn_id)
            .filter("role", "assistant")
            .order_by("id ASC")
        )
        if self.mp.uid is not None:
            q = q.filter("id", self.mp.uid, ">")
        return q.get()

    def anchor_row(self) -> Transcript | None:
        if self.mp.uid is None:
            return None
        return Transcript.filter("id", self.mp.uid).first()

    def deliberation_score(self) -> float:
        row = self.anchor_row()
        return float(row.deliberation_score) if row and row.deliberation_score is not None else 0.0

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
            content, role=self.mp.config.role, settled=0,
            tool_call_id=str(tool_call_id) if tool_call_id is not None else None, joined=joined,
        )
        if joined:
            self.mp.push_websocket(TurnSignal.updated(self.mp))
        return row_id

    def append_assistant(self, content: str, *, settled: bool) -> int:
        row_id = self._append(content, role="assistant", settled=int(settled))
        self.mp.push_websocket(TurnSignal.updated(self.mp))
        return row_id

    def settle(self, row_id: int) -> None:
        Transcript.filter("id", row_id).update(settled=1)
        self.mp.push_websocket(TurnSignal.updated(self.mp))

    def set_deliberation_score(self, score: float) -> None:
        row = self.anchor_row()
        if row is not None:
            row.set_deliberation_score(score)

    def _append(
        self, content: str, *, role: str, settled: int,
        tool_call_id: str | None = None, joined: bool = False,
    ) -> int:
        loc = self._location()
        row = Transcript(
            channel=self.mp.channel, role=role, content=content,
            turn_id=self.mp.turn_id, thread_id=Thread.ensure(self.mp.channel, self.mp.turn_id),
            settled=settled, xml_migrated=1,
            deliberation_score=0.0,
            location_lat=loc.get("lat"), location_lon=loc.get("lon"),
            location_name=loc.get("name"),
            tool_call_id=tool_call_id, joined=int(joined),
        ).save()
        return cast("int", row.id)

    def _location(self) -> dict[str, object]:
        from configs.enums.channels import Channel  # noqa: PLC0415
        if self.mp.channel != Channel.USER.value:
            return {}
        from services.locale_service import get_location  # noqa: PLC0415
        try:
            return get_location()
        except Exception as exc:  # noqa: BLE001 — a geo hiccup must not lose the row
            logger.warning(
                "[TranscriptService] location backfill failed for %s: %s",
                self.mp.channel, exc,
            )
            return {}
