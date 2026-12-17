from __future__ import annotations

from typing import ClassVar, cast

from flask import g
from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.response.provider import ProviderAvailable
from services.account_provider_service import AccountProviderService
from services.provider_db_service import ProviderDbService


class ProviderAvailableAction(Action):
    """The providers the signed-in account may run chat on — the chat picker's list."""

    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"get"})
    response_dto = {"get": DocumentedResponse(ProviderAvailable, listing=True)}

    def get(self, id: int | str) -> ResponseReturnValue:
        self.require_create_sentinel(id)
        allowed = set(AccountProviderService().allowed_provider_ids(cast(int, g.user_id)))
        items = [
            ProviderAvailable.from_row(row)
            for row in ProviderDbService().list_providers_summary()
            if cast(int, row["id"]) in allowed
        ]
        return ProviderAvailable.listing(items, 1, len(items), len(items))