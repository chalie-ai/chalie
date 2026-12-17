from __future__ import annotations

from datetime import datetime
from typing import ClassVar, cast

from api.request import Request
from api.request.wrapper import WrapperCreate
from api.response.wrapper import Wrapper, WrapperCreated
from api.endpoint import DocumentedResponse, Endpoint
from exceptions import EndpointError, NotFoundError
from flask.typing import ResponseReturnValue
from services.wrapper_auth_service import WrapperAuthService


class WrappersEndpoint(Endpoint):
    """REST endpoints for external wrapper token management."""

    id_type: ClassVar[type[int] | type[str]] = str
    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"post"})
    master_only: ClassVar[bool] = True
    request_dto: ClassVar[type[Request] | None] = WrapperCreate
    response_dto = {
        "get_all": DocumentedResponse(Wrapper, listing=True),
        "get": DocumentedResponse(Wrapper),
        "post": DocumentedResponse(
            WrapperCreated,
            extras=((405, "POST only supports the create sentinel id (-1)"),),
        ),
    }

    def _service(self) -> WrapperAuthService:
        return WrapperAuthService()

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        if not self.is_create(id):
            return self.not_allowed()

        if not isinstance(data, WrapperCreate):
            raise EndpointError("Missing request body")

        raw_token, wrapper_id = self._service().create_token(
            name=data.name,
            metadata=data.metadata,
        )
        return WrapperCreated(wrapper_id=wrapper_id, token=raw_token).single(), 201

    def get_all(self, page: int = 1, limit: int = 20) -> ResponseReturnValue:
        all_wrappers = self._service().list_wrappers()
        items = [
            Wrapper(
                id=cast(str, row["id"]),
                wrapper_id=cast(str, row["wrapper_id"]),
                name=cast(str, row["name"]),
                metadata=cast(dict[str, object], row["metadata"]),
                last_seen_at=cast(datetime | None, row["last_seen_at"]),
                created_at=cast(datetime, row["created_at"]),
            )
            for row in all_wrappers
        ]
        total = len(items)
        start = (page - 1) * limit
        end = start + limit
        page_items = items[start:end]
        return Wrapper.listing(page_items, page=page, limit=limit, total=total)

    def get(self, id: int | str) -> ResponseReturnValue:
        wrapper = self._service().get_wrapper(cast(str, id))
        if wrapper is None:
            raise NotFoundError("Wrapper not found")
        return Wrapper(
            id=cast(str, wrapper["id"]),
            wrapper_id=cast(str, wrapper["wrapper_id"]),
            name=cast(str, wrapper["name"]),
            metadata=cast(dict[str, object], wrapper["metadata"]),
            last_seen_at=cast(datetime | None, wrapper["last_seen_at"]),
            created_at=cast(datetime, wrapper["created_at"]),
        ).single()

    def delete(self, id: int | str) -> ResponseReturnValue:
        if not self._service().revoke(cast(str, id)):
            raise NotFoundError("Wrapper not found")
        return "", 204
