from __future__ import annotations

import json
import os
from typing import ClassVar, cast

from flask import send_file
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


class ToolCallsImage(Action):
    """Action serving the image one vision call looked at, shrunk to a thumbnail size."""

    id_type: ClassVar[type[int] | type[str]] = int
    cookie_only_methods: ClassVar[frozenset[str]] = frozenset({"get"})
    response_dto = {
        "get": DocumentedResponse(
            not_found=True,
            extras=((200, "Image bytes (image/png, or the file's own image media type)"),),
        ),
    }

    def get(self, id: int | str) -> ResponseReturnValue:
        if self.is_create(id):
            raise NotFoundError("Not found")

        call = ToolCall.get(cast("int", id))
        if call is None or call.tool_name != VisionAbility.NAME:
            raise NotFoundError("Not found")

        path = _image_path(call)
        if is_pdf(path):
            path, mime = PdfImage(path).overview(), "image/png"
        else:
            sniffed = image_media_type(path)
            if sniffed is None:
                raise NotFoundError("Not found")
            fitted = fit(path)
            mime = "image/png" if fitted != path else sniffed
            path = fitted

        response = send_file(path, mimetype=mime, as_attachment=False)
        response.headers["Content-Security-Policy"] = "sandbox"
        response.headers["Cache-Control"] = f"private, max-age={PREVIEW_MAX_AGE_SECONDS}"
        return response
