from __future__ import annotations

import mimetypes
import os
from typing import ClassVar, cast

from flask import send_file
from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from exceptions import NotFoundError
from services.file_mapper_service import FileMapperService

PREVIEW_MAX_AGE_SECONDS = 7 * 24 * 60 * 60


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
        documents_root = FileMapperService.get_documents_path()
        full_path = os.path.realpath(os.path.join(documents_root, relpath))

        if not FileMapperService.validate_document_path(full_path) or not os.path.isfile(full_path):
            raise NotFoundError("File not found")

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
