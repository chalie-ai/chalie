from __future__ import annotations

from typing import ClassVar, cast

from flask import g, request
from flask.typing import ResponseReturnValue

from api.action import Action
from api.auth import requested_account
from api.endpoint import DocumentedResponse
from exceptions import EndpointError
from api.response.policies import BlockedEntryResponse
from api.response.response import Response
from services.locale_service import format_date
from services.policy_manager import PolicyManager


class BlockedAction(Action):
    """Action to read or clear the blocked-action log."""

    master_only: ClassVar[bool] = True

    response_dto = {
        "get": DocumentedResponse(BlockedEntryResponse, listing=True, not_found=False),
        "delete": DocumentedResponse(not_found=False),
    }

    def _service(self) -> PolicyManager:
        return PolicyManager()

    def get(self, id: int | str) -> ResponseReturnValue:
        limit_str = request.args.get("limit", "50")
        try:
            limit = int(limit_str)
        except ValueError:
            raise EndpointError("Invalid limit parameter")
        limit = max(1, min(limit, 500))

        entries = self._service().get_blocked_log(cast(int, requested_account()), limit=limit)
        dtos = [
            BlockedEntryResponse(
                action_id=entry["action_id"],
                context=entry["context"],
                reason=entry["reason"],
                created_at=format_date(entry["created_at"], cast(int, g.user_id)) or "",
            )
            for entry in entries
        ]
        total = len(dtos)
        return Response.listing(dtos, page=1, limit=max(total, 1), total=total)

    def delete(self, id: int | str) -> ResponseReturnValue:
        self._service().clear_blocked_log(cast(int, requested_account()))
        return "", 204
