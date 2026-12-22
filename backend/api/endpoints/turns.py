from __future__ import annotations

import re
from typing import ClassVar, cast

from flask import g, request
from flask.typing import ResponseReturnValue

from api.endpoint import DocumentedResponse, Endpoint
from api.response.threads import Turn
from exceptions import EndpointError, NotFoundError
from models.transcript import Transcript
from services.turn_serializer_service import get_service as _serializer

_FIELD = re.compile(r"[a-z_][a-z0-9_]*")


def _fields() -> list[str]:
    fields = [f for f in request.args.get("fields", "").split(",") if f]
    bad = [f for f in fields if not _FIELD.fullmatch(f)]
    if bad:
        raise EndpointError(f"fields must be parameter names: {', '.join(bad)}")
    return fields


class TurnsEndpoint(Endpoint):
    """The turn resource: one turn of a thread, read on its own."""

    id_type: ClassVar[type[int] | type[str]] = int
    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"get"})

    response_dto = {
        "get": DocumentedResponse(Turn),
    }

    def get(self, id: int | str) -> ResponseReturnValue:
        transcript_id = cast("int", id)
        if not Transcript.owned(transcript_id, cast(int, g.user_id)):
            raise NotFoundError("Not found")
        turn = _serializer().turn(transcript_id, _fields(), cast(int, g.user_id))
        if turn is None:
            raise NotFoundError("Not found")
        return Turn.model_validate(turn).single()
