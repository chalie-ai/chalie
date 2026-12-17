from __future__ import annotations

from typing import ClassVar, cast

from flask import g, request
from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.response.threads import ThreadBatch, ThreadBlock
from api.thread_page import ThreadPage
from api.thread_scope import ThreadScope
from models.thread import Thread
from services.turn_serializer_service import get_service as _serializer


class ThreadsBatch(Action):
    """Batch turn-block read for the conversation feed."""

    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"get"})
    response_dto = {"get": DocumentedResponse(ThreadBatch, not_found=False)}

    def get(self, id: int | str) -> ResponseReturnValue:
        scope = ThreadScope.from_query()
        user_id = cast(int, g.user_id)
        turn_ids = [int(t) for t in request.args.getlist("id[]") if t.isdigit()]
        owned = set(
            cast("list[int]", Thread.filter_in("turn_id", turn_ids)
             .filter("channel", scope.channel)
             .filter("user_id", user_id)
             .pluck("turn_id"))
        )
        turn_ids = [t for t in turn_ids if t in owned]
        page = ThreadPage.from_query()
        blocks = [
            ThreadBlock.model_validate(
                _serializer().serialize(
                    scope.channel, turn_id, scope.type, page.limit, page.before, user_id=user_id,
                ),
            )
            for turn_id in turn_ids
        ]
        return ThreadBatch(blocks=blocks).single()
