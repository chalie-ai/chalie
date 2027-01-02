from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.request.provider_role import NullableProviderRef
from api.response.provider import Provider
from api.response.provider_role import ProviderRole
from configs.enums.provider_type import ProviderType
from exceptions import EndpointError, NotFoundError
from services.provider_db_service import PROVIDER_ROLES, ProviderDbService
from services.provider_probe import invalidate_provider_cache


class ProviderRoleAction(Action):
    """Reads or pins the provider for the role named by the action's verb."""

    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"get", "post"})
    master_only: ClassVar[bool] = True
    request_dto: ClassVar[type[Request] | None] = NullableProviderRef
    response_dto = {
        "get": DocumentedResponse(ProviderRole),
        "post": DocumentedResponse(
            ProviderRole,
            extras=((400, "Provider does not support this role"), (404, "Provider not found")),
        ),
    }

    def __init__(self, slug: str, verb: str) -> None:
        super().__init__(slug, verb)
        self._role = ProviderType(verb)

    def get(self, id: int | str) -> ResponseReturnValue:
        self.require_create_sentinel(id)
        row, source = ProviderDbService().role_provider_status(self._role)
        return ProviderRole(
            provider=Provider.from_row(row) if row else None, source=source,
        ).single()

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        self.require_create_sentinel(id)
        provider_id = cast(NullableProviderRef, data).provider_id
        service = ProviderDbService()

        if provider_id is not None:
            row = service.get_provider_by_id(provider_id)
            if not row:
                raise NotFoundError("Provider not found")
            if not PROVIDER_ROLES[self._role].can_serve(row):
                raise EndpointError(f"Provider does not support {self.verb}")

        service.set_role_provider(self._role, provider_id)
        invalidate_provider_cache()
        return self.get(id)
