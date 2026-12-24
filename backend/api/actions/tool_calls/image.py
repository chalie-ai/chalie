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
from services.image_description import image_media_type
from services.image_fit import fit
from services.pdf_image import PdfImage, is_pdf
from services.tmp_storage import new_tmp_path
from services.video_media import video_media_type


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
        fresh = _is_fresh(cache, source)
        video = video_media_type(source)
        if video is not None:
            path, mime = source, video
        elif is_pdf(source):
            path = cache if fresh else _served(cache, PdfImage(source).overview())
            mime = "image/png"
        else:
            sniffed = image_media_type(source)
            if sniffed is None:
                raise NotFoundError("Not found")
            if fresh:
                path, mime = cache, "image/png"
            else:
                fitted = fit(source)
                if fitted == source:
                    path, mime = source, sniffed
                else:
                    path, mime = _served(cache, fitted), "image/png"

        response = send_file(path, mimetype=mime, as_attachment=False)
        response.headers["Content-Security-Policy"] = "sandbox"
        response.headers["Cache-Control"] = f"private, max-age={PREVIEW_MAX_AGE_SECONDS}"
        return response
