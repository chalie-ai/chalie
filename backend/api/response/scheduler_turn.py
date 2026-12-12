from __future__ import annotations

from .response import Response


class SchedulerTurn(Response):
    """One active prompt-schedule thread: its ``thread_id`` is the schedule's own
    ``id``, with the prompt as ``preview`` and the crontab fields alongside."""

    thread_id: int
    gist: str | None = None
    preview: str
    minute: str = "*"
    hour: str = "*"
    day: str = "*"
    month: str = "*"
    weekday: str = "*"
