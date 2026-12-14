from __future__ import annotations

import logging
from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.request.browser import BrowserHistoryRequest
from exceptions import NotFoundError
from tools.browser import session, tabs

logger = logging.getLogger(__name__)


class BrowserHistory(Action):
    """Action moving an open tab through its history."""

    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"post"})
    request_dto: ClassVar[type[Request] | None] = BrowserHistoryRequest
    response_dto = {"post": DocumentedResponse(extras=((404, "No open tab"),))}

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        if self.is_create(id):
            raise NotFoundError("Not found")
        action = cast(BrowserHistoryRequest, data).action
        tab = tabs.get(str(id))
        if tab is not None:
            try:
                session.history_tab(tab.id, action)
            except LookupError:
                tab = None
        logger.info("[BROWSER] panel history %s tab=%s url=%s outcome=%s", action, id, tab.url if tab else "-",
                    "ok" if tab else "not-found")
        if tab is None:
            raise NotFoundError("Not found")
        return "", 204
