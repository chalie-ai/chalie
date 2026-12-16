from __future__ import annotations

import logging
from typing import TYPE_CHECKING

from models.thread import Thread

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

logger = logging.getLogger(__name__)
LOG_PREFIX = "[THREAD GIST]"

MAX_SUMMARY_WORDS = 10


class GistService:
    """Upsert + batch-read the per-thread topical-label index."""

    def __init__(self, mp: MessageProcessor) -> None:
        self.mp = mp

    def upsert(self, channel: str, turn_id: int, gist: str) -> bool:
        gist = (gist or "").strip()
        if not gist:
            return False
        words = gist.split()
        if len(words) > MAX_SUMMARY_WORDS:
            gist = " ".join(words[:MAX_SUMMARY_WORDS])
        try:
            stored = Thread.set_summary(channel, turn_id, gist, unnamed_only=True)
        except Exception as exc:
            logger.warning("%s upsert failed for %s turn=%s: %s", LOG_PREFIX, channel, turn_id, exc)
            return False
        if not stored:
            logger.warning("%s no unnamed thread for %s turn=%s; label skipped", LOG_PREFIX, channel, turn_id)
        return stored

    def bulk_get(self, channel: str, turn_ids: list[int]) -> dict[int, str]:
        try:
            return Thread.summaries(channel, turn_ids)
        except Exception as exc:
            logger.debug("%s bulk_get failed for %s: %s", LOG_PREFIX, channel, exc)
            return {}
