from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.endpoints.accounts import Accounts
from api.request import Request
from api.request.accounts import AccountProviderGrant
from api.response.accounts import AccountResponse
from contracts.constants.auth import MASTER_USER_ID
from exceptions import EndpointError, NotFoundError
from models.user import User
from services.account_provider_service import AccountProviderService


class AccountsProviders(Action):
    """The master grants one account the providers it may run chat on."""

    id_type: ClassVar[type[int] | type[str]] = int
    master_only: ClassVar[bool] = True
    request_dto: ClassVar[type[Request] | None] = AccountProviderGrant
    response_dto = {
        "post": DocumentedResponse(
            AccountResponse,
            extras=(
                (400, "An account needs at least one existing provider"),
                (404, "Account not found"),
            ),
        ),
    }

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        user_id = cast(int, id)
        if User.get(user_id) is None:
            raise NotFoundError("Account not found")
        if user_id == MASTER_USER_ID:
            raise EndpointError("the master uses every provider")
        dto = cast(AccountProviderGrant, data)
        try:
            AccountProviderService().set_allowed(user_id, dto.provider_ids)
        except ValueError as exc:
            raise EndpointError(str(exc)) from exc
        updated = User.get(user_id)
        if updated is None:
            raise NotFoundError("Account not found")
        return Accounts._to_response(updated).single()