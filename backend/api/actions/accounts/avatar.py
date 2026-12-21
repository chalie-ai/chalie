from __future__ import annotations

from typing import ClassVar, cast

from flask import request
from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.response.profile import ProfileAvatarResponse
from api.response.response import Response
from exceptions import EndpointError, NotFoundError
from models.user import User
from services.account_service import AccountService


class AccountsAvatarAction(Action):
    """Master-uploaded avatar PNG for one account (multipart field ``file``)."""

    id_type: ClassVar[type[int] | type[str]] = int
    master_only: ClassVar[bool] = True
    response_dto = {
        "post": DocumentedResponse(
            ProfileAvatarResponse,
            extras=(
                (400, "Invalid upload (not PNG, or larger than 1 MiB)"),
                (404, "Account not found"),
                (422, "No file uploaded"),
            ),
        ),
    }

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        user_id = cast(int, id)
        if User.get(user_id) is None:
            raise NotFoundError("Account not found")
        if "file" not in request.files:
            return Response.failure("No file uploaded"), 422
        upload = request.files["file"].read()
        try:
            avatar = AccountService.save_avatar(user_id, upload)
        except ValueError as exc:
            raise EndpointError(str(exc)) from exc
        return ProfileAvatarResponse(avatar=avatar).single()