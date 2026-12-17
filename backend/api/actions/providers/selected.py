from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from exceptions import NotFoundError
from api.request import Request
from api.request.provider_role import ProviderRef
from api.response.provider import Provider
from api.response.provider_role import ProviderRole
from services.provider_db_service import ProviderDbService
from services.provider_probe import invalidate_provider_cache


class ProviderSelected(Action):
    """Action for reading/pinning the active main provider."""

    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"get", "post"})
    master_only: ClassVar[bool] = True
    request_dto: ClassVar[type[Request] | None] = ProviderRef
    response_dto = {
        "get": DocumentedResponse(ProviderRole),
        "post": DocumentedResponse(ProviderRole, extras=((404, "Provider not found"),)),
    }

    def get(self, id: int | str) -> ResponseReturnValue:
        self.require_create_sentinel(id)
        row = ProviderDbService().get_selected_provider()
        return ProviderRole(
            provider=Provider.from_row(row) if row else None,
            source="explicit" if row else "none",
        ).single()

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        self.require_create_sentinel(id)
        dto = cast(ProviderRef, data)
        service = ProviderDbService()
        row = service.get_provider_by_id(dto.provider_id)
        if not row:
            raise NotFoundError("Provider not found")
        service.set_selected_provider(dto.provider_id)
        invalidate_provider_cache()
        return ProviderRole(provider=Provider.from_row(row), source="explicit").single()
