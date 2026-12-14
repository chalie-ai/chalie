from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.endpoint import DocumentedResponse, Endpoint
from api.response.tool_calls import ToolCallDetail
from exceptions import NotFoundError
from services.turn_serializer_service import get_service as _serializer


class ToolCallsEndpoint(Endpoint):
    """The tool-call resource: one call's params, result and lifecycle."""

    id_type: ClassVar[type[int] | type[str]] = int
    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"get"})

    response_dto = {
        "get": DocumentedResponse(ToolCallDetail),
    }

    def get(self, id: int | str) -> ResponseReturnValue:
        record = _serializer().tool_call(cast("int", id))
        if record is None:
            raise NotFoundError("Not found")
        return ToolCallDetail.model_validate(record).single()
