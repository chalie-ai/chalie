from __future__ import annotations

import shutil
import tempfile
from pathlib import Path
from typing import ClassVar

import pyzipper
from flask import request
from flask.typing import ResponseReturnValue
from werkzeug.utils import secure_filename

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.response.snapshot import SnapshotImportResult
from exceptions import ConflictError, EndpointError, SnapshotError
from services.snapshot_service import SnapshotService

_SNAPSHOT_MAX_UPLOAD_BYTES = 50 * 1024 ** 3
_DEFAULT_UPLOAD_NAME = "snapshot.zip"


class SnapshotImportAction(Action):
    """Stage an uploaded snapshot and request a restart to apply it."""

    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"post"})
    _post_may_create: ClassVar[bool] = False
    master_only: ClassVar[bool] = True
    response_dto = {"post": DocumentedResponse(SnapshotImportResult)}

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        request.max_content_length = _SNAPSHOT_MAX_UPLOAD_BYTES

        file = request.files.get("file")
        if file is None:
            raise EndpointError("No file provided")
        password = request.form.get("password") or None

        tmp_dir = Path(tempfile.mkdtemp(prefix="chalie-snapshot-upload-"))
        try:
            safe_name = secure_filename(file.filename or _DEFAULT_UPLOAD_NAME)
            upload_path = tmp_dir / safe_name
            file.save(str(upload_path))
            SnapshotService().stage_import(upload_path, password)
        except SnapshotError as e:
            raise ConflictError(str(e)) from e
        except pyzipper.BadZipFile as e:
            raise ConflictError(f"Not a valid snapshot archive: {e}") from e
        except RuntimeError as e:
            raise ConflictError(str(e)) from e
        finally:
            shutil.rmtree(str(tmp_dir), ignore_errors=True)

        from services.restart_service import request_restart
        request_restart()
        return SnapshotImportResult(restarting=True).single(), 200
