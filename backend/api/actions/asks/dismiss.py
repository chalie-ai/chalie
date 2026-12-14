from __future__ import annotations

from typing import ClassVar

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from exceptions import NotFoundError
from services.ask_user import AskUser


class AsksDismiss(Action):
    """Action closing an open ask without an answer."""

    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"post"})
    response_dto = {"post": DocumentedResponse(extras=((404, "No open ask"),))}

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        if self.is_create(id) or not AskUser.cancel(str(id)):
            raise NotFoundError("Not found")
        return "", 204
