from __future__ import annotations

from typing import TYPE_CHECKING, Self

from models.ws_message import WsMessage

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor


class TurnSignal(WsMessage):
    """A lean transient turn-progress frame: updated, deleted, provider_retry, context_size, message_queue, compacting or compacted."""

    @classmethod
    def updated(cls, mp: "MessageProcessor") -> Self:
        return cls(
            status="updated",
            thread_id=mp.turn_id,
            turn_id=mp.execution.input_id if mp.execution is not None else None,
            type=mp.config.type_value(),
        )

    @classmethod
    def message_queue(cls, mp: "MessageProcessor", thread_id: int) -> Self:
        return cls(status="message_queue", type=mp.config.type_value(), thread_id=thread_id)

    @classmethod
    def queued(cls, type_: str, thread_id: int) -> Self:
        return cls(status="message_queue", type=type_, thread_id=thread_id)

    @classmethod
    def upserted(cls, type_: str, thread_id: int) -> Self:
        return cls(status="updated", type=type_, thread_id=thread_id)

    @classmethod
    def deleted(cls, type_: str, thread_id: int) -> Self:
        return cls(status="deleted", type=type_, thread_id=thread_id)

    @classmethod
    def provider_retry(
        cls,
        thread_id: int | None,
        type_: str | None,
        attempt: int,
        max_attempts: int,
        message: str,
    ) -> Self:
        return cls(
            status="provider_retry",
            thread_id=thread_id,
            type=type_,
            attempt=attempt,
            max_attempts=max_attempts,
            message=message,
        )

    @classmethod
    def context_size(cls, mp: "MessageProcessor", context_size: float) -> Self:
        return cls(
            status="context_size",
            thread_id=mp.turn_id,
            type=mp.config.type_value(),
            context_size=context_size,
        )

    @classmethod
    def compacting(cls, mp: "MessageProcessor") -> Self:
        return cls(status="compacting", thread_id=mp.turn_id, type=mp.config.type_value())

    @classmethod
    def compacted(cls, mp: "MessageProcessor", tokens_saved: int | None, after_id: int | None) -> Self:
        return cls(
            status="compacted",
            thread_id=mp.turn_id,
            type=mp.config.type_value(),
            tokens_saved=tokens_saved,
            after_id=after_id,
        )
