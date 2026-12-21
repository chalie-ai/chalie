from __future__ import annotations

import re
from typing import ClassVar

from flask import request, send_file
from flask.typing import ResponseReturnValue

from api.endpoint import DocumentedResponse, Endpoint
from exceptions import NotFoundError
from models.user import User
from services.file_mapper_service import FileMapperService

_AVATAR_CACHE_SECONDS = 86400
_UPLOADED_TOKEN = re.compile(r"u[0-9]+\Z")


class Avatars(Endpoint):
    """Serves one account's uploaded avatar PNG (``?access_token=`` for ``<img src>``, ``?v=`` picks the upload)."""

    url_token_auth: ClassVar[bool] = True
    response_dto = {
        "get": DocumentedResponse(
            not_found=True,
            extras=((200, "Avatar PNG bytes (image/png)"),),
        ),
    }

    def get(self, id: int | str) -> ResponseReturnValue:
        try:
            user_id = int(id)
        except ValueError as exc:
            raise NotFoundError("Not found") from exc
        user = User.get(user_id)
        if user is None:
            raise NotFoundError("Not found")
        token = request.args.get("v") or ""
        if not _UPLOADED_TOKEN.fullmatch(token):
            raise NotFoundError("Not found")
        path = FileMapperService.get_avatar_path(user_id, token)
        if not path.is_file():
            raise NotFoundError("Not found")
        response = send_file(path, mimetype="image/png", as_attachment=False)
        response.headers["Cache-Control"] = f"private, max-age={_AVATAR_CACHE_SECONDS}"
        return response