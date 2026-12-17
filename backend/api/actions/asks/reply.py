from __future__ import annotations

from typing import ClassVar, cast

from flask import g
from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.request.asks import AskReplyRequest
from exceptions import AskReplyInvalid, EndpointError, NotFoundError
from services.ask_user import AskUser


class AsksReply(Action):
    """Action answering an open ask."""

    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"post"})
    request_dto = AskReplyRequest
    response_dto = {"post": DocumentedResponse(extras=((404, "No open ask"),))}

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        if self.is_create(id):
            raise NotFoundError("Not found")
        ask_id = str(id)
        owner = AskUser.owner_of(ask_id)
        if owner is not None and owner != cast(int, g.user_id):
            raise NotFoundError("Not found")
        dto = cast(AskReplyRequest, data)
        try:
            replied = AskUser.reply(ask_id, dto.value)
        except AskReplyInvalid as exc:
            raise EndpointError(str(exc)) from exc
        if not replied:
            raise NotFoundError("Not found")
        return "", 204
