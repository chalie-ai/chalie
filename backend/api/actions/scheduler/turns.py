from __future__ import annotations

from typing import ClassVar, cast

from flask import g
from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.response.scheduler_turn import SchedulerTurn
from models.scheduled_item import ScheduledItem
from models.thread import Thread


class SchedulerTurns(Action):
    """Action listing prompt-schedule threads, one row per schedule."""

    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"get"})
    response_dto = {"get": DocumentedResponse(SchedulerTurn, listing=True)}

    def get(self, id: int | str) -> ResponseReturnValue:
        self.require_create_sentinel(id)
        schedules = ScheduledItem.recent(cast(int, g.user_id))
        gists = Thread.summaries(ScheduledItem.SCHEDULE_CHANNEL, [cast(int, s.id) for s in schedules])
        items = [
            SchedulerTurn(
                thread_id=cast(int, s.id),
                gist=gists.get(cast(int, s.id)),
                preview=s.message,
                minute=s.cron_minute,
                hour=s.cron_hour,
                day=s.cron_dom,
                month=s.cron_month,
                weekday=s.cron_dow,
            )
            for s in schedules
        ]
        return SchedulerTurn.listing(items, page=1, limit=max(len(items), 1), total=len(items))
