"""AutoArchiveAction — read and write how long an idle thread waits before
Chalie archives it.

Covers:
- GET  /api/settings/auto-archive → get  (the idle window, or null when off)
- POST /api/settings/auto-archive → post (pick a window; null switches it off)

The setting is process-wide with no per-resource id, so both handlers ignore
``id``. Off is the absence of a ``settings`` row, so GET answers null for that
and POST answers it by deleting the row — the same shape the vision and
delegate provider pins use, and the reason no ``False``/``0`` sentinel exists.
The hourly sweep that acts on this window is
:class:`~cron.jobs.auto_archive.AutoArchiveJob`.
"""

from __future__ import annotations

from typing import cast

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.request.settings import AutoArchiveChange
from api.response.settings import AutoArchiveResponse
from services.thread_archive_service import ThreadArchiveService


class AutoArchiveAction(Action):
    """Action for reading/writing the auto-archive window — no per-resource id."""

    request_dto = AutoArchiveChange
    # id is ignored on both verbs (one instance-wide setting, nothing to look up
    # and miss), so neither verb can emit a structural 404.
    response_dto = {
        "get": DocumentedResponse(AutoArchiveResponse, not_found=False),
        "post": DocumentedResponse(AutoArchiveResponse, not_found=False),
    }

    def get(self, id: int | str) -> ResponseReturnValue:
        """Read the idle window in days; null means the sweep is off."""
        return AutoArchiveResponse(days=ThreadArchiveService.idle_days()).single()

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        """Write the idle window, or clear it; id is ignored (singleton)."""
        change = cast("AutoArchiveChange", data)
        ThreadArchiveService.set_idle_days(change.days)
        return AutoArchiveResponse(days=change.days).single()
