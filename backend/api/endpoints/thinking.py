from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.endpoint import DocumentedResponse, Endpoint
from api.response.thinking import ThinkingTraces
from exceptions import NotFoundError
from services.turn_serializer_service import get_service as _serializer


class ThinkingEndpoint(Endpoint):
    """The thinking resource: one transcript row's chain-of-thought traces."""

    id_type: ClassVar[type[int] | type[str]] = int
    cookie_only_methods: ClassVar[frozenset[str]] = frozenset({"get"})

    response_dto = {
        "get": DocumentedResponse(ThinkingTraces),
    }

    def get(self, id: int | str) -> ResponseReturnValue:
        traces = _serializer().thinking(cast("int", id))
        if traces is None:
            raise NotFoundError("Not found")
        return ThinkingTraces.model_validate({"transcript_id": id, "traces": traces}).single()
