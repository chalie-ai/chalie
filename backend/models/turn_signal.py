"""Transient mid-turn WS signal frames the spine emits (§4.1).

Four lean kinds with no persisted counterpart: ``updated`` (TranscriptService
or ToolCallService pokes a surface to refetch the turn's block), ``provider_retry``
(ProviderService toasts that an upstream resend is underway — a notice, not a
turn state), ``context_size`` (MessageProcessor reports what the response it
just kept occupied of the model's window — the context ring's live feed, the
same number the thread's row stores) and ``message_queue`` (MessageProcessor
tells a surface the waiting message of a lane changed — queued, merged, edited
on the surface, or taken off to open its turn — so it refetches
``GET /api/threads/queue``; an Action that edited one pushes the same frame
through ``TurnSignal.queued``, since it has no turn and so no mp). Each
is a fixed wire shape the frontend router (``utils/driftDispatcher.ts::
_dispatchTurnSignal``) discriminates on ``status``: ``updated`` →
``{status, turn_id, type}``; ``provider_retry`` adds ``message`` / ``attempt``
/ ``max_attempts``; ``context_size`` adds ``context_size``; ``message_queue`` →
``{status, type, thread_id}``.
Subclasses
:class:`~models.ws_message.WsMessage` — kwargs field storage plus the
all-public-fields ``to_dict`` it inherits, no ``save``, no service reach; the
owning service hands one to ``Websocket.broadcast`` (Rule 9).
"""

from __future__ import annotations

from typing import TYPE_CHECKING, Self

from models.ws_message import WsMessage

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor


class TurnSignal(WsMessage):
    """A lean transient turn-progress frame: ``updated``, ``provider_retry``,
    ``context_size`` or ``message_queue``."""

    @classmethod
    def updated(cls, mp: "MessageProcessor") -> Self:
        """Poke a surface to refetch the turn's block. Carries no broadcast gate
        of its own — callers emit through ``mp.push_websocket``, the one pre-flight
        that drops the frame for a non-broadcasting or internal-channel turn:
        ``mp.push_websocket(TurnSignal.updated(mp))``."""
        return cls(status="updated", turn_id=mp.turn_id, type=mp.config.type_value())

    @classmethod
    def message_queue(cls, mp: "MessageProcessor", thread_id: int) -> Self:
        """Tell a surface the waiting message of lane ``thread_id`` changed —
        queued, merged, or taken off to open its turn — so it refetches
        ``GET /api/threads/queue``. Like ``updated``, it holds no broadcast
        gate of its own — callers emit through ``mp.push_websocket``:
        ``mp.push_websocket(TurnSignal.message_queue(mp, thread_id))``."""
        return cls(status="message_queue", type=mp.config.type_value(), thread_id=thread_id)

    @classmethod
    def queued(cls, type_: str, thread_id: int) -> Self:
        """The same ``message_queue`` frame from the surface's side of the queue:
        an Action that rewrote a waiting message (``POST
        /api/threads/edit/<turn_id>``) pushes this so every open surface
        refetches ``GET /api/threads/queue``. It has no turn to speak for, so it
        names the channel type and the lane directly instead of borrowing them
        from an mp."""
        return cls(status="message_queue", type=type_, thread_id=thread_id)

    @classmethod
    def provider_retry(
        cls,
        turn_id: int | None,
        type_: str | None,
        attempt: int,
        max_attempts: int,
        message: str,
    ) -> Self:
        """Toast that an upstream resend is underway; the turn stays in flight."""
        return cls(
            status="provider_retry",
            turn_id=turn_id,
            type=type_,
            attempt=attempt,
            max_attempts=max_attempts,
            message=message,
        )

    @classmethod
    def context_size(cls, mp: "MessageProcessor", context_size: float) -> Self:
        """Report what the response this turn just kept occupied of the model's
        window, as a fraction (0..1) — the context ring's live feed, emitted once
        per kept response, because that is exactly when the fraction moves. It
        carries the fraction and nothing else: the thread's row stores this same
        number and every thread payload hands the surface the same one, so no
        surface ever recomputes it from token counts or a window. Like
        ``updated``, it holds no broadcast gate of its own — callers emit through
        ``mp.push_websocket``."""
        return cls(
            status="context_size",
            turn_id=mp.turn_id,
            type=mp.config.type_value(),
            context_size=context_size,
        )
