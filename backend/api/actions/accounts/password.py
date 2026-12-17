from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.response.accounts import AccountPassword
from contracts.constants.auth import MASTER_USER_ID
from exceptions import EndpointError, NotFoundError
from models.user import User
from services.account_service import AccountService


class AccountsPassword(Action):
    """Regenerates an account's password and returns it once."""

    id_type: ClassVar[type[int] | type[str]] = int
    master_only: ClassVar[bool] = True
    response_dto = {
        "post": DocumentedResponse(
            AccountPassword,
            extras=(
                (400, "The master account's password cannot be regenerated"),
                (404, "Account not found"),
            ),
        ),
    }

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        user_id = cast(int, id)
        if User.get(user_id) is None:
            raise NotFoundError("Account not found")
        if user_id == MASTER_USER_ID:
            raise EndpointError("the master account cannot regenerate its own password")
        return AccountPassword(password=AccountService.regenerate_password(user_id)).single()