from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.request.settings import AutoArchiveChange
from api.response.settings import AutoArchiveResponse
from services.thread_archive_service import ThreadArchiveService


class AutoArchiveAction(Action):
    """Action for reading/writing the auto-archive window — no per-resource id."""

    master_only: ClassVar[bool] = True

    request_dto = AutoArchiveChange
    response_dto = {
        "get": DocumentedResponse(AutoArchiveResponse, not_found=False),
        "post": DocumentedResponse(AutoArchiveResponse, not_found=False),
    }

    def get(self, id: int | str) -> ResponseReturnValue:
        return AutoArchiveResponse(days=ThreadArchiveService.idle_days()).single()

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        change = cast("AutoArchiveChange", data)
        ThreadArchiveService.set_idle_days(change.days)
        return AutoArchiveResponse(days=change.days).single()
