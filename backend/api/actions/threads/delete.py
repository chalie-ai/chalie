from __future__ import annotations

from typing import ClassVar, cast

from flask import g
from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.response.threads import ThreadDelete
from api.thread_scope import ThreadScope
from exceptions import ConflictError, NotFoundError
from models.thread import Thread
from models.turn_signal import TurnSignal
from services.attachment_store import AttachmentStore
from services.thread_archive_service import ThreadArchiveService
from services.thread_delete_service import ThreadDeleteService
from services.websocket import Websocket


def _guard(channel: str, turn_id: int) -> None:
    if Thread.owned(channel, turn_id, cast(int, g.user_id)) is None:
        raise NotFoundError("Thread not found")
    reason = ThreadArchiveService.refusal(channel, turn_id, "Delete")
    if reason is not None:
        raise ConflictError(reason)


class ThreadsDelete(Action):
    """Deletes a thread and everything it spawned, permanently."""

    id_type: ClassVar[type[int] | type[str]] = int
    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"delete"})
    response_dto = {
        "delete": DocumentedResponse(
            ThreadDelete,
            extras=((409, "Thread is still working"),),
        ),
    }

    def delete(self, id: int | str) -> ResponseReturnValue:
        scope = ThreadScope.from_query()
        turn_id = cast("int", id)
        removed = ThreadDeleteService.remove(scope.channel, turn_id, cast(int, g.user_id), _guard)
        AttachmentStore.remove_thread_folders(removed)
        Websocket.send_to(cast(int, g.user_id), TurnSignal.deleted(scope.type, turn_id))
        return ThreadDelete(thread_id=turn_id, type=scope.type).single()
