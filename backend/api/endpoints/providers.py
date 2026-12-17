from __future__ import annotations

import sqlite3
from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.endpoint import DocumentedResponse, Endpoint
from exceptions import EndpointError, NotFoundError
from api.request import Request
from api.request.provider import ProviderRequest
from api.response.provider import Provider
from services.provider_db_service import ProviderDbService
from services.provider_probe import DUPLICATE_NAME_MSG, invalidate_provider_cache, safe_validation_msg

_PROVIDER_NOT_FOUND = "Provider not found"


class Providers(Endpoint):
    """CRUD endpoint for LLM provider configuration."""

    id_type: ClassVar[type[int] | type[str]] = int
    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"get_all", "get", "post", "delete"})
    master_only: ClassVar[bool] = True
    request_dto: ClassVar[type[Request] | None] = ProviderRequest
    response_dto = {
        "get_all": DocumentedResponse(Provider, listing=True),
        "get": DocumentedResponse(Provider),
        "post": DocumentedResponse(
            Provider,
            extras=(
                (404, "Provider not found"),
                (409, "A provider with that name already exists"),
            ),
        ),
        "delete": DocumentedResponse(
            extras=((409, "Provider is in use"),), not_found=False
        ),
    }

    def _service(self) -> ProviderDbService:
        return ProviderDbService()

    def get_all(self, page: int = 1, limit: int = 20) -> ResponseReturnValue:
        items = [Provider.from_row(row) for row in self._service().list_providers_summary()]
        total = len(items)
        start = (page - 1) * limit
        return Provider.listing(items[start : start + limit], page=page, limit=limit, total=total)

    def get(self, id: int | str) -> ResponseReturnValue:
        row = self._service().get_provider_by_id(cast(int, id))
        if row is None:
            raise NotFoundError(_PROVIDER_NOT_FOUND)
        return Provider.from_row(row).single()

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        dto = cast(ProviderRequest, data)
        if self.is_create(id):
            return self._create(dto)
        return self._update(cast(int, id), dto)

    def delete(self, id: int | str) -> ResponseReturnValue:
        try:
            self._service().delete_provider(cast(int, id))
        except ValueError as exc:
            return Provider.failure(safe_validation_msg(exc)), 409
        invalidate_provider_cache()
        return "", 204

    def _create(self, dto: ProviderRequest) -> ResponseReturnValue:
        if dto.name is None:
            raise EndpointError("name is required")
        if dto.platform is None:
            raise EndpointError("platform is required")
        try:
            row = cast(
                "dict[str, object]",
                self._service().create_provider(dto.model_dump(mode="json", exclude_none=True)),
            )
        except ValueError as exc:
            return Provider.failure(safe_validation_msg(exc)), 400
        except sqlite3.IntegrityError:
            return Provider.failure(DUPLICATE_NAME_MSG), 409
        invalidate_provider_cache()
        return Provider.from_row(row).single(), 201

    def _update(self, provider_id: int, dto: ProviderRequest) -> ResponseReturnValue:
        try:
            row = self._service().update_provider(provider_id, dto.model_dump(mode="json", exclude_unset=True))
        except ValueError as exc:
            return Provider.failure(safe_validation_msg(exc)), 400
        except sqlite3.IntegrityError:
            return Provider.failure(DUPLICATE_NAME_MSG), 409
        if row is None:
            raise NotFoundError(_PROVIDER_NOT_FOUND)
        invalidate_provider_cache()
        return Provider.from_row(row).single()
