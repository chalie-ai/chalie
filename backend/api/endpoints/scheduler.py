from __future__ import annotations

import logging
import threading
from typing import ClassVar, cast

from flask import g
from flask.typing import ResponseReturnValue

from api.endpoint import DocumentedResponse, Endpoint
from exceptions import NotFoundError
from api.request import Request
from api.request.scheduler_item import SchedulerItemRequest
from api.response.scheduler_item import SchedulerItem
from models.scheduled_item import ScheduledItem
from services.locale_service import parse_local
from services.scheduler_service import delete_scheduled_item
from services.time_utils import utc_now

logger = logging.getLogger(__name__)

_ITEM_NOT_FOUND = "Scheduled item not found"


def _embed(item_id: int, message: str) -> None:
    try:
        from services.scheduler_service import embed_scheduled_item
        embed_scheduled_item(item_id, message)
    except Exception as exc:
        logger.warning("[SCHEDULER API] Embedding failed (non-fatal): %s", exc)


class Scheduler(Endpoint):
    """CRUD endpoint for scheduled prompts."""

    id_type: ClassVar[type[int] | type[str]] = int
    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"get_all", "get", "post", "delete"})
    request_dto: ClassVar[type[Request] | None] = SchedulerItemRequest
    response_dto = {
        "get_all": DocumentedResponse(SchedulerItem, listing=True),
        "get": DocumentedResponse(SchedulerItem),
        "post": DocumentedResponse(SchedulerItem, extras=((404, _ITEM_NOT_FOUND),)),
        "delete": DocumentedResponse(),
    }

    def get_all(self, page: int = 1, limit: int = 20) -> ResponseReturnValue:
        items = [SchedulerItem.from_model(item) for item in ScheduledItem.recent(cast(int, g.user_id))]
        total = len(items)
        start = (page - 1) * limit
        return SchedulerItem.listing(items[start : start + limit], page=page, limit=limit, total=total)

    def get(self, id: int | str) -> ResponseReturnValue:
        item = ScheduledItem.owned(cast(int, id), cast(int, g.user_id))
        if item is None:
            raise NotFoundError(_ITEM_NOT_FOUND)
        return SchedulerItem.from_model(item).single()

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        dto = cast(SchedulerItemRequest, data)
        if self.is_create(id):
            return self._create(dto)
        return self._update(cast(int, id), dto)

    def delete(self, id: int | str) -> ResponseReturnValue:
        item_id = cast(int, id)
        item = ScheduledItem.owned(item_id, cast(int, g.user_id))
        if item is None:
            raise NotFoundError(_ITEM_NOT_FOUND)
        delete_scheduled_item(item_id, cast(int, g.user_id))
        return "", 204

    def _create(self, dto: SchedulerItemRequest) -> ResponseReturnValue:
        start_at_utc = parse_local(dto.start_at, cast(int, g.user_id)) if dto.start_at else utc_now()
        item = ScheduledItem.create(
            cast(int, g.user_id),
            message=dto.message,
            start_at=start_at_utc.isoformat(),
            cron_minute=dto.minute,
            cron_hour=dto.hour,
            cron_dom=dto.day,
            cron_month=dto.month,
            cron_dow=dto.weekday,
            enabled=1 if dto.enabled else 0,
            channel=dto.channel,
            created_by_session=None,
        )
        item_id = cast(int, item.id)
        saved = ScheduledItem.get(item_id)

        threading.Thread(
            target=_embed, args=(item_id, dto.message),
            daemon=True, name="scheduler-embed",
        ).start()
        return SchedulerItem.from_model(cast(ScheduledItem, saved)).single(), 201

    def _update(self, item_id: int, dto: SchedulerItemRequest) -> ResponseReturnValue:
        item = ScheduledItem.owned(item_id, cast(int, g.user_id))
        if item is None:
            raise NotFoundError(_ITEM_NOT_FOUND)
        item.start_at = parse_local(dto.start_at, cast(int, g.user_id)).isoformat() if dto.start_at else item.start_at
        item.message = dto.message
        item.cron_minute = dto.minute
        item.cron_hour = dto.hour
        item.cron_dom = dto.day
        item.cron_month = dto.month
        item.cron_dow = dto.weekday
        item.enabled = 1 if dto.enabled else 0
        item.save()
        return SchedulerItem.from_model(item).single()
