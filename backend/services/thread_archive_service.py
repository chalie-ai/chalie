"""ThreadArchiveService — the one rule saying whether a thread may be archived,
and the idle sweep that applies it when nobody asks.

Archiving was a person's act, decided in ``POST /api/threads/archive/<turn_id>``.
An idle-thread sweep reaches the very same threads from the other side, and the
two must refuse for exactly the same reasons, so :meth:`refusal` is the single
place those two refusals live: the thread's own turn still working
(:meth:`~models.turn_execution.TurnExecution.open_turn`) and an answer still to
come from a subagent (:func:`~abilities.message_subagent.awaits_reply`). The
endpoint turns a refusal into its 409 and the sweep turns it into a skip — one
path, one statement of the rule (CASE-LAW VII).

The sweep is the settings side of the same feature. The idle window is one
``settings`` row holding the days, and the row's ABSENCE is the off state — the
"no row = off" shape :class:`~services.provider_db_service.ProviderDbService`
uses for the vision and delegate pins, so nothing stores a sentinel and nothing
can disagree with it. One pass reads every candidate in ONE set-based query
(:meth:`~models.thread.Thread.idle_candidates`) rather than one query per
thread, then refuses-or-archives through the shared rule.

Thin orchestrator (Rule-3 depth): it owns the setting's shape and the refusal
rule, and delegates every read and write to the owning model.
"""

from __future__ import annotations

import logging
from dataclasses import dataclass
from typing import ClassVar

from abilities.message_subagent import awaits_reply
from configs.channels import config_for
from configs.enums.config_type import ConfigTypeEnum
from models.setting import Setting
from models.thread import Thread
from models.turn_execution import TurnExecution

logger = logging.getLogger(__name__)


@dataclass(frozen=True)
class AutoArchiveResult:
    """What one idle-archive pass reports: the window it ran against (None =
    the setting is off, so nothing was looked at) and the threads it archived."""

    days: int | None
    archived: int


def thread_list_channels() -> tuple[str, ...]:
    """The channels whose threads the person's `thread list` shows, and so the
    only ones an idle sweep may archive: one per routing ``ConfigType``, which is
    exactly what :class:`~api.thread_scope.ThreadScope` resolves — the list and
    its archive action name a type and reach the channel through
    :func:`~configs.channels.config_for`, and that factory answers for no other.

    A ``delegate:*`` channel is deliberately absent: a subagent's turn has a
    ``threads`` row of its own and is read by its bare channel, but it is never
    in the list and never archived, so sweeping those channels would hide turns
    the person never sees in the first place."""
    return tuple(sorted({config_for(config_type).channel for config_type in ConfigTypeEnum}))


class ThreadArchiveService:
    """The shared archive rule, and the hourly idle sweep that uses it."""

    WORKING: ClassVar[str] = "This thread is still working. Archive it once it finishes."
    SUBAGENT: ClassVar[str] = "A subagent in this thread is still working. Archive it once it finishes."

    @staticmethod
    def refusal(channel: str, turn_id: int) -> str | None:
        """Why the thread ``(channel, turn_id)`` cannot be archived right now,
        or None when it can — the two refusals, stated once for the endpoint and
        the sweep alike.

        The thread's own turn is still running, or an answer is still to come
        from a subagent it spawned or messaged: archiving either one would close
        a thread whose next words are already on the way, and an archived thread
        refuses them (they are dropped). Both refusals are momentary, which is
        why they come back as a reason the caller can say out loud rather than a
        raise the sweep would have to catch."""
        if TurnExecution.open_turn(channel, turn_id) is not None:
            return ThreadArchiveService.WORKING
        if awaits_reply(channel, turn_id):
            return ThreadArchiveService.SUBAGENT
        return None

    @staticmethod
    def idle_days() -> int | None:
        """The idle window in days, or None when the sweep is off.

        Off is the ABSENCE of the ``settings`` row, so there is no value to
        misread as off; a row that somehow holds a non-number is read as off too
        rather than sweeping on a window nobody chose."""
        raw = Setting.get_value(Setting.AUTO_ARCHIVE_DAYS)
        if raw is None:
            return None
        try:
            return int(raw)
        except ValueError:
            logger.warning("[ARCHIVE] Ignoring non-numeric %s value %r", Setting.AUTO_ARCHIVE_DAYS, raw)
            return None

    @staticmethod
    def set_idle_days(days: int | None) -> None:
        """Store the idle window, or remove the row to switch the sweep off."""
        if days is None:
            Setting.delete_key(Setting.AUTO_ARCHIVE_DAYS)
        else:
            Setting.set(
                Setting.AUTO_ARCHIVE_DAYS, str(days), "int",
                "Days a thread stays idle before Chalie archives it; no row = never",
            )

    def run(self) -> AutoArchiveResult:
        """Archive every idle thread, honouring the shared refusal rule.

        Off is a clean no-op: with no row nothing is read and nothing is
        archived. A thread the rule refuses is skipped, not raised over — the
        sweep has no caller to fail, and that thread is a candidate again on the
        next hourly pass, by which time its turn has usually ended."""
        days = self.idle_days()
        if days is None:
            return AutoArchiveResult(days=None, archived=0)
        archived = 0
        for channel, turn_id in Thread.idle_candidates(days, thread_list_channels()):
            if self.refusal(channel, turn_id) is not None:
                continue
            if Thread.set_archived(channel, turn_id, True):
                archived += 1
        return AutoArchiveResult(days=days, archived=archived)
