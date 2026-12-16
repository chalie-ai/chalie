from __future__ import annotations

from typing import ClassVar, cast

from flask import g
from flask.typing import ResponseReturnValue

from api.endpoint import DocumentedResponse, Endpoint
from api.response.thinking import ThinkingTraces
from exceptions import NotFoundError
from models.transcript import Transcript
from services.turn_serializer_service import get_service as _serializer


class ThinkingEndpoint(Endpoint):
    """The thinking resource: one transcript row's chain-of-thought traces."""

    id_type: ClassVar[type[int] | type[str]] = int
    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"get"})

    response_dto = {
        "get": DocumentedResponse(ThinkingTraces),
    }

    def get(self, id: int | str) -> ResponseReturnValue:
        transcript_id = cast("int", id)
        if not Transcript.owned(transcript_id, cast(int, g.user_id)):
            raise NotFoundError("Not found")
        traces = _serializer().thinking(transcript_id)
        if traces is None:
            raise NotFoundError("Not found")
        return ThinkingTraces.model_validate({"transcript_id": id, "traces": traces}).single()
