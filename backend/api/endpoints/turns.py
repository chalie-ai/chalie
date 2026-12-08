from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.endpoint import DocumentedResponse, Endpoint
from api.response.threads import Turn
from exceptions import NotFoundError
from services.turn_serializer_service import get_service as _serializer


class TurnsEndpoint(Endpoint):
    """The turn resource: one turn of a thread, read on its own."""

    id_type: ClassVar[type[int] | type[str]] = int
    cookie_only_methods: ClassVar[frozenset[str]] = frozenset({"get"})

    response_dto = {
        "get": DocumentedResponse(Turn),
    }

    def get(self, id: int | str) -> ResponseReturnValue:
        turn = _serializer().turn(cast("int", id))
        if turn is None:
            raise NotFoundError("Not found")
        return Turn.model_validate(turn).single()
