from __future__ import annotations

from typing import cast

from flask import g, request
from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.response.profile import ProfileAvatarResponse
from api.response.response import Response
from exceptions import EndpointError
from services.account_service import AccountService


class ProfileAvatarAction(Action):
    """Upload the signed-in account's avatar PNG (multipart field ``file``); ``id`` is ignored."""

    response_dto = {
        "post": DocumentedResponse(
            ProfileAvatarResponse,
            extras=(
                (400, "Invalid upload (not PNG, or larger than 1 MiB)"),
                (422, "No file uploaded"),
            ),
        ),
    }

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        if "file" not in request.files:
            return Response.failure("No file uploaded"), 422
        upload = request.files["file"].read()
        try:
            avatar = AccountService.save_avatar(cast(int, g.user_id), upload)
        except ValueError as exc:
            raise EndpointError(str(exc)) from exc
        return ProfileAvatarResponse(avatar=avatar).single()