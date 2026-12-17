from __future__ import annotations

import shutil
from typing import ClassVar, cast

from flask import after_this_request, send_file
from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.request.snapshot import SnapshotExportRequest
from services.snapshot_service import SnapshotService


class SnapshotExportAction(Action):
    """Export the entire instance as a downloadable ZIP archive."""

    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"post"})
    _post_may_create: ClassVar[bool] = False
    master_only: ClassVar[bool] = True
    request_dto = SnapshotExportRequest
    response_dto = {"post": DocumentedResponse()}

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        dto = cast(SnapshotExportRequest, data)
        zip_path = SnapshotService().export(password=dto.password)
        workspace = zip_path.parent

        @after_this_request
        def _cleanup(response: object) -> object:
            shutil.rmtree(str(workspace), ignore_errors=True)
            return response

        return send_file(
            str(zip_path),
            mimetype="application/zip",
            as_attachment=True,
            download_name=zip_path.name,
        )
