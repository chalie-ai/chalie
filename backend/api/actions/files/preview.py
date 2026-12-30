from __future__ import annotations

import mimetypes
import os
from typing import ClassVar, cast

from flask import g, send_file
from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from exceptions import NotFoundError
from models.thread import Thread
from services.attachment_store import AttachmentStore

PREVIEW_MAX_AGE_SECONDS = 7 * 24 * 60 * 60
FILE_NOT_FOUND = "File not found"


class FilesPreview(Action):
    """Action streaming file bytes for inline browser preview."""

    id_type: ClassVar[type[int] | type[str]] = str
    id_converter: ClassVar[str] = "path"
    url_token_auth: ClassVar[bool] = True
    response_dto = {"get": DocumentedResponse(not_found=True)}

    def get(self, id: int | str) -> ResponseReturnValue:
        if self.is_create(id):
            raise NotFoundError("Not found")

        relpath = cast(str, id)
        try:
            full_path, thread_id = AttachmentStore.locate(relpath)
        except ValueError as exc:
            raise NotFoundError(FILE_NOT_FOUND) from exc
        if thread_id is not None:
            owner = Thread.filter("id", thread_id).filter("user_id", cast(int, g.user_id)).first()
            if owner is None:
                raise NotFoundError(FILE_NOT_FOUND)

        if not os.path.isfile(full_path):
            raise NotFoundError(FILE_NOT_FOUND)

        mime = mimetypes.guess_type(full_path)[0] or "application/octet-stream"
        basename = os.path.basename(full_path)

        response = send_file(
            full_path,
            mimetype=mime,
            as_attachment=False,
            download_name=basename,
        )
        response.headers["Content-Security-Policy"] = "sandbox"
        if mime.startswith("image/"):
            response.headers["Cache-Control"] = f"private, max-age={PREVIEW_MAX_AGE_SECONDS}"
        return response
