from __future__ import annotations

from typing import cast

from flask import g
from flask.typing import ResponseReturnValue

from api.action import Action
from api.actions.profile.details import profile_details
from api.endpoint import DocumentedResponse
from api.request import Request
from api.request.profile import ProfileUsernameRequest
from api.response.profile import ProfileDetailsResponse
from exceptions import ConflictError, EndpointError, NotFoundError
from models.user import User
from services.account_service import AccountService, UsernameTaken


class ProfileUsernameAction(Action):
    """Rename the signed-in account; ``id`` is ignored."""

    request_dto = ProfileUsernameRequest
    response_dto = {
        "post": DocumentedResponse(
            ProfileDetailsResponse,
            extras=(
                (400, "Invalid username"),
                (409, "Username is already taken"),
            ),
        ),
    }

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        dto = cast(ProfileUsernameRequest, data)
        user_id = cast(int, g.user_id)
        user = User.get(user_id)
        if user is None:
            raise NotFoundError("Not found")
        try:
            AccountService.edit(
                user_id,
                username=dto.username,
                name=user.name,
                gender=user.gender,
                dob=user.dob,
                avatar=user.avatar,
            )
        except UsernameTaken as exc:
            raise ConflictError(str(exc)) from exc
        except ValueError as exc:
            raise EndpointError(str(exc)) from exc
        updated = User.get(user_id)
        if updated is None:
            raise NotFoundError("Not found")
        return profile_details(updated).single()