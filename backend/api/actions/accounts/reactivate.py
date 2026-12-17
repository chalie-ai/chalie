from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from exceptions import EndpointError, NotFoundError
from models.user import User
from services.account_service import AccountService


class AccountsReactivate(Action):
    """Reactivates a deactivated account; the master's own id is refused."""

    id_type: ClassVar[type[int] | type[str]] = int
    master_only: ClassVar[bool] = True
    response_dto = {
        "post": DocumentedResponse(
            extras=(
                (400, "The master account cannot be deactivated or reactivated"),
                (404, "Account not found"),
            ),
        ),
    }

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        user_id = cast(int, id)
        if User.get(user_id) is None:
            raise NotFoundError("Account not found")
        try:
            AccountService.set_active(user_id, True)
        except ValueError as exc:
            raise EndpointError(str(exc)) from exc
        return "", 204