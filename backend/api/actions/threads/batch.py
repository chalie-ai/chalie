from __future__ import annotations

from typing import ClassVar

from flask import request
from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.response.threads import ThreadBatch, ThreadBlock
from api.thread_page import ThreadPage
from api.thread_scope import ThreadScope
from services.turn_serializer_service import get_service as _serializer


class ThreadsBatch(Action):
    """Batch turn-block read for the conversation feed."""

    cookie_only_methods: ClassVar[frozenset[str]] = frozenset({"get"})
    response_dto = {"get": DocumentedResponse(ThreadBatch, not_found=False)}

    def get(self, id: int | str) -> ResponseReturnValue:
        """Invoked by Action dispatch for GET /api/threads/batch"""
        scope = ThreadScope.from_query()
        turn_ids = [int(t) for t in request.args.getlist("id[]") if t.isdigit()]
        page = ThreadPage.from_query()
        blocks = [
            ThreadBlock.model_validate(
                _serializer().serialize(scope.channel, turn_id, scope.type, page.limit, page.before),
            )
            for turn_id in turn_ids
        ]
        return ThreadBatch(blocks=blocks).single()
