from __future__ import annotations

import json
import os
from typing import ClassVar, cast

from flask import g, send_file
from flask.typing import ResponseReturnValue

from abilities.vision import VisionAbility
from api.action import Action
from api.actions.files.preview import PREVIEW_MAX_AGE_SECONDS
from api.endpoint import DocumentedResponse
from configs.enums.param_key import Keys
from exceptions import NotFoundError
from models.tool_call import ToolCall
from services.tmp_storage import new_tmp_path
from services.viewable import Viewable


def _image_path(call: ToolCall) -> str:
    try:
        params = json.loads(call.params)
    except (json.JSONDecodeError, TypeError):
        raise NotFoundError("Not found") from None
    if not isinstance(params, dict):
        raise NotFoundError("Not found")
    image = params.get(Keys.image)
    if not isinstance(image, str) or not os.path.isfile(image):
        raise NotFoundError("Not found")
    return image


def _is_fresh(cache: str, source: str) -> bool:
    try:
        return os.path.getmtime(cache) >= os.path.getmtime(source)
    except OSError:
        return False


def _served(cache: str, rendered: str) -> str:
    os.replace(rendered, cache)
    return cache


class ToolCallsImage(Action):
    """Action serving what one vision call looked at: an image shrunk to a thumbnail, or the video."""

    id_type: ClassVar[type[int] | type[str]] = int
    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"get"})
    url_token_auth: ClassVar[bool] = True
    response_dto = {
        "get": DocumentedResponse(
            not_found=True,
            extras=((200, "Image bytes (image/png, or the file's own image media type), or the video file itself"),),
        ),
    }

    def get(self, id: int | str) -> ResponseReturnValue:
        if self.is_create(id):
            raise NotFoundError("Not found")

        call = ToolCall.get(cast("int", id))
        if call is None or call.tool_name != VisionAbility.NAME:
            raise NotFoundError("Not found")
        if not ToolCall.owned(cast("int", id), cast(int, g.user_id)):
            raise NotFoundError("Not found")

        source = _image_path(call)
        cache = new_tmp_path(f"thumb_{id}.png")
        viewable = Viewable.of(source)
        if viewable is None:
            raise NotFoundError("Not found")
        if viewable.kind == "image" and _is_fresh(cache, source):
            path, mime = cache, "image/png"
        else:
            shown = viewable.fitted()
            path, mime = (source if shown is viewable else _served(cache, shown.path)), shown.mime

        response = send_file(path, mimetype=mime, as_attachment=False)
        response.headers["Content-Security-Policy"] = "sandbox"
        response.headers["Cache-Control"] = f"private, max-age={PREVIEW_MAX_AGE_SECONDS}"
        return response
