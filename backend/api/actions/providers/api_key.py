from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.response.provider_credential import ProviderCredential
from exceptions import NotFoundError
from services.provider_db_service import ProviderDbService


class ProviderApiKey(Action):
    """Action returning one stored provider's decrypted API key."""

    id_type: ClassVar[type[int] | type[str]] = int
    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"get"})
    master_only: ClassVar[bool] = True
    response_dto = {"get": DocumentedResponse(ProviderCredential)}

    def get(self, id: int | str) -> ResponseReturnValue:
        if self.is_create(id):
            raise NotFoundError("Not found")
        row = ProviderDbService().get_provider_by_id(cast(int, id))
        if row is None:
            raise NotFoundError("Provider not found")
        return ProviderCredential(
            id=cast(int, row["id"]),
            api_key=cast("str | None", row.get("api_key")),
        ).single()
