from __future__ import annotations

from typing import cast

from flask import g
from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.request.profile import ProfilePasswordRequest
from exceptions import EndpointError
from services.account_service import AccountService


class ProfilePasswordAction(Action):
    """Change the signed-in account's password; ``id`` is ignored."""

    request_dto = ProfilePasswordRequest
    response_dto = {
        "post": DocumentedResponse(
            extras=(
                (400, "Wrong current password, or new password shorter than 8 characters"),
            ),
        ),
    }

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        dto = cast(ProfilePasswordRequest, data)
        try:
            AccountService.change_password(
                cast(int, g.user_id), dto.current_password, dto.new_password
            )
        except ValueError as exc:
            raise EndpointError(str(exc)) from exc
        return "", 204