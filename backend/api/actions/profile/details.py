from __future__ import annotations

from typing import cast

from flask import g
from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.request.profile import ProfileDetailsRequest
from api.response.profile import ProfileDetailsResponse
from exceptions import EndpointError, NotFoundError
from models.user import User
from services.account_service import AccountService


def profile_details(user: User) -> ProfileDetailsResponse:
    return ProfileDetailsResponse(
        id=cast(int, user.id),
        username=user.username,
        name=user.name,
        gender=user.gender,
        dob=user.dob,
        avatar=user.avatar,
        is_master=user.is_master,
        introduction=User.introduction(cast(int, user.id)),
    )


class ProfileDetailsAction(Action):
    """Read/update the signed-in account's profile; ``id`` is ignored."""

    request_dto = ProfileDetailsRequest
    response_dto = {
        "get": DocumentedResponse(ProfileDetailsResponse, not_found=False),
        "post": DocumentedResponse(
            ProfileDetailsResponse,
            extras=((400, "Invalid profile data"),),
        ),
    }

    def get(self, id: int | str) -> ResponseReturnValue:
        user = User.get(cast(int, g.user_id))
        if user is None:
            raise NotFoundError("Not found")
        return profile_details(user).single()

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        dto = cast(ProfileDetailsRequest, data)
        user_id = cast(int, g.user_id)
        user = User.get(user_id)
        if user is None:
            raise NotFoundError("Not found")
        try:
            AccountService.edit(
                user_id,
                username=user.username,
                name=(dto.name.strip() or None) if dto.name is not None else None,
                gender=(dto.gender.strip() or None) if dto.gender is not None else None,
                dob=(dto.dob.strip() or None) if dto.dob is not None else None,
                avatar=dto.avatar if dto.avatar is not None else user.avatar,
            )
        except ValueError as exc:
            raise EndpointError(str(exc)) from exc
        updated = User.get(user_id)
        if updated is None:
            raise NotFoundError("Not found")
        return profile_details(updated).single()