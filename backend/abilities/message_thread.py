# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""MessageThreadAbility — one chat thread's message to another chat thread.

Only a turn of the person's chat may send one, from the thread it runs in. The
message goes through :meth:`MessageProcessor.deliver`, as every other sender's
does: it opens a turn of its own in the named thread, or waits in that thread's
queue behind the turn working there. Its input row is linked to this call's
``tool_calls`` id, which is how the receiving thread and the interface tell
which thread sent it. It is queued under a role naming the sending thread, so
messages waiting from two threads stay two rows and neither loses its sender.

Refused before anything is written: a message to the calling thread itself
(:data:`_SELF`) and a ``thread_id`` no thread holds (:data:`_NOT_FOUND`) —
``deliver`` would open a turn on any number. An archived thread is refused by
``deliver`` itself (:class:`~exceptions.ThreadArchived`), inside the
transaction it would queue or open in (:data:`_ARCHIVED`). Only the message the
call carries is delivered, and only into the thread it names.
"""

from __future__ import annotations

from typing import ClassVar

from abilities._ability import UNKNOWN_TOOL, Ability
from abilities._result import ToolResult
from abilities.list_threads import ListThreadsAbility
from configs.enums.ability_category import AbilityCategory
from configs.enums.channels import Channel
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.thread_params_bag import MessageThreadParams
from exceptions import ThreadArchived
from models.thread import Thread
from models.tool_call import ToolCall
from models.transcript import Transcript

#: What the sending thread is told once its message has been taken: the thread
#: it went to, and that nothing is awaited back unless it asked for it.
RECEIVED = (
    "Thread {thread} has received your message and will notify you if needs be. "
    "Do not expect a response unless you asked for it. "
    "You will be invoked again if the thread messages you"
)

_SELF = "Thread {thread_id} is this thread. Send to another thread_id from {list_threads}."
_NOT_FOUND = "No thread with thread_id {thread_id}. Call {list_threads} for the ids."
_ARCHIVED = "Thread {thread} is archived. It takes no messages until the person restores it."


class MessageThreadAbility(Ability[MessageThreadParams]):
    NAME: ClassVar[str] = "message_thread"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.CONVERSATION
    PARAMS: ClassVar[type[ParamBag] | None] = MessageThreadParams
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.thread_id, Keys.message)}
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "message thread",
        "tell another thread",
        "send to another session",
    )

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.thread_id: {"type": "integer", "description": f"The thread's thread_id, from {ListThreadsAbility.NAME}."},
            Keys.message: {"type": "string", "description": "What to send."},
        },
        "required": [Keys.thread_id, Keys.message],
    }

    def get_summary(self) -> str:
        return "Send a message to another of your chat threads; it opens a turn there."

    def get_examples(self) -> list[str]:
        return [
            "send the trip planning thread the hotel I settled on",
            "tell my other conversation the fence is booked",
            "message the thread working on the taxes the missing invoice number",
            "let the other session know the meeting moved to Thursday",
            "pass the config change to the chat debugging the deploy",
            "ask my other thread whether the tickets are already booked",
        ]

    def get_search_tooltip(self) -> str:
        return self.get_summary()

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: MessageThreadParams) -> ToolResult:
        # Lazy: the chat's config and the controller both load this module.
        from configs.channels import UserConfig  # noqa: PLC0415
        from controllers.message_processor import MessageProcessor  # noqa: PLC0415

        mp = self.mp
        if mp is None:
            raise RuntimeError(f"{self.NAME}.run() dispatched without a bound MessageProcessor")
        # Only a thread of the person's chat takes this tool: the thread that
        # sent is this turn's own.
        if mp.channel != Channel.USER:
            return ToolResult.err(UNKNOWN_TOOL.format(tool_name=self.NAME), code="unknown-tool")
        if params.thread_id == mp.turn_id:
            return ToolResult.err(
                _SELF.format(thread_id=params.thread_id, list_threads=ListThreadsAbility.NAME),
                code="thread-self",
            )
        target = Thread.of(Channel.USER, params.thread_id)
        if target is None:
            # deliver takes any number: without this the message would be
            # queued where no listing, and so no person, can reach it.
            return ToolResult.err(
                _NOT_FOUND.format(thread_id=params.thread_id, list_threads=ListThreadsAbility.NAME),
                code="thread-not-found",
            )
        if self.tool_call_id is None:
            raise RuntimeError(f"{self.NAME}: {mp.channel} turn {mp.turn_id} ran it without a tool_calls row")
        try:
            MessageProcessor.deliver(
                UserConfig(), params.message, role=f"thread:{mp.turn_id}", thread_id=params.thread_id,
                tool_call_id=self.tool_call_id,
            )
        except ThreadArchived:
            # deliver refuses an archived thread inside its own transaction,
            # before anything is queued or opened.
            return ToolResult.err(_ARCHIVED.format(thread=thread_label(target)), code="thread-archived")
        return ToolResult.ok(RECEIVED.format(thread=thread_label(target)))


#: The chat turn a message another of the person's threads sent through this
#: tool opens: which thread it came from — by label for the reader, by
#: ``thread_id`` for the answer — and how a reply goes back (:func:`sender`).
THREAD_MESSAGE = (
    "Thread {thread} (thread_id {thread_id}) has sent the following message; {message}\n---\n\n"
    f"If it asks for a reply, send it with `{MessageThreadAbility.NAME}` to thread_id {{thread_id}}."
)


def thread_label(thread: Thread) -> str:
    """How a thread is named to the model: its summary, or ``#<thread_id>``
    while nothing has named it."""
    return thread.summary if thread.summary is not None else f"#{thread.turn_id}"


def sender(call: ToolCall) -> Thread:
    """The chat thread that made the ``message_thread`` ``call`` — there for as
    long as the call is: the call is anchored to a row of the turn that made it,
    and a thread row exists from the first row of its turn and is never deleted.
    ``tool_calls`` carries no turn column, so the sending turn is read off that
    anchoring row; on the person's channel it is the thread's ``thread_id``."""
    origin = Transcript.get(call.transcript_id)
    if origin is None or origin.turn_id is None:
        raise RuntimeError(f"{call.tool_name} call {call.id}: its row {call.transcript_id} is gone or has no turn")
    thread = Thread.of(Channel.USER, origin.turn_id)
    if thread is None:
        raise RuntimeError(f"{call.tool_name} call {call.id}: thread {origin.turn_id} has no thread row")
    return thread
