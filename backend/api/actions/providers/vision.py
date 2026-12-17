from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from exceptions import EndpointError, NotFoundError
from api.request import Request
from api.request.provider_role import NullableProviderRef
from api.response.provider import Provider
from api.response.provider_role import ProviderRole
from services.provider_db_service import ProviderDbService
from services.provider_probe import invalidate_provider_cache


class ProviderVision(Action):
    """Action for reading/pinning the vision-capable provider role."""

    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"get", "post"})
    master_only: ClassVar[bool] = True
    request_dto: ClassVar[type[Request] | None] = NullableProviderRef
    response_dto = {
        "get": DocumentedResponse(ProviderRole),
        "post": DocumentedResponse(
            ProviderRole,
            extras=((400, "Provider does not support vision"), (404, "Provider not found")),
        ),
    }

    def get(self, id: int | str) -> ResponseReturnValue:
        self.require_create_sentinel(id)
        status = ProviderDbService().get_vision_provider_status()
        row = cast("dict[str, object] | None", status['provider'])
        return ProviderRole(
            provider=Provider.from_row(row) if row else None,
            source=cast(str, status['source']),
        ).single()

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        self.require_create_sentinel(id)
        dto = cast(NullableProviderRef, data)
        service = ProviderDbService()

        if dto.provider_id is None:
            service.set_vision_provider(None)
            return ProviderRole(provider=None, source='none').single()

        row = service.get_provider_by_id(dto.provider_id)
        if not row:
            raise NotFoundError("Provider not found")
        if not row.get('supports_vision'):
            raise EndpointError("Provider does not support vision")

        service.set_vision_provider(dto.provider_id)
        invalidate_provider_cache()
        return ProviderRole(provider=Provider.from_row(row), source='explicit').single()
