from __future__ import annotations

import logging
import threading
from typing import cast

from configs.channels import ThreadGistConfig
from models.thread import Thread
from models.transcript import Transcript
from models.turn_signal import TurnSignal
from services.websocket import Websocket

logger = logging.getLogger(__name__)
_LOG_PREFIX = "[THREAD GIST]"


def maybe_ingest_gist(
    trigger_channel: str, trigger_turn_id: int, trigger_type: str | None
) -> None:
    if trigger_channel is None or trigger_turn_id is None:
        return
    logger.info("%s firing for %s turn=%s", _LOG_PREFIX, trigger_channel, trigger_turn_id)
    t = threading.Thread(
        target=_run_gist_processor,
        args=(trigger_channel, trigger_turn_id, trigger_type),
        daemon=True,
        name="thread-gist",
    )
    t.start()


def generate_gist(trigger_channel: str, trigger_turn_id: int) -> str | None:
    from controllers.message_processor import MessageProcessor

    thread = Thread.of(trigger_channel, trigger_turn_id)
    if thread is None:
        logger.warning("%s gist for %s turn=%s skipped — no thread row", _LOG_PREFIX, trigger_channel, trigger_turn_id)
        return None
    mp = MessageProcessor.process(
        ThreadGistConfig(thread.user_id),
        metadata={"trigger_channel": trigger_channel, "trigger_turn_id": trigger_turn_id},
    )
    return mp.result() or None


def _persist_gist(trigger_channel: str, trigger_turn_id: int, raw_gist: str) -> bool:
    from controllers.message_processor import MessageProcessor

    title = _title_of(trigger_channel, trigger_turn_id, raw_gist)
    if not title:
        logger.warning(
            "%s gist for %s turn=%s dropped — no title and no opening message: %r",
            _LOG_PREFIX, trigger_channel, trigger_turn_id, raw_gist[:120],
        )
        return False
    thread = Thread.of(trigger_channel, trigger_turn_id)
    if thread is None:
        logger.warning("%s gist persist for %s turn=%s dropped — no thread row", _LOG_PREFIX, trigger_channel, trigger_turn_id)
        return False
    inert = MessageProcessor(ThreadGistConfig(thread.user_id))
    return inert.gist_service.upsert(trigger_channel, trigger_turn_id, title)


def _title_of(trigger_channel: str, trigger_turn_id: int, reply: str) -> str:
    title = ThreadGistConfig.title_in(reply)
    if title:
        return title
    opening = Transcript.opening_row(trigger_channel, trigger_turn_id)
    if opening is None:
        return ""
    words = " ".join(cast("str", opening.get("content") or "").split()[:5])
    logger.warning(
        "%s no title in the reply for %s turn=%s — using the opening words: %r",
        _LOG_PREFIX, trigger_channel, trigger_turn_id, words,
    )
    return words


def _run_gist_processor(
    trigger_channel: str, trigger_turn_id: int, trigger_type: str | None
) -> None:
    try:
        gist = generate_gist(trigger_channel, trigger_turn_id)
        if gist and _persist_gist(trigger_channel, trigger_turn_id, gist):
            _broadcast_updated(trigger_channel, trigger_turn_id, trigger_type)
    except Exception as exc:
        logger.warning("%s processor failed: %s", _LOG_PREFIX, exc)


def _broadcast_updated(trigger_channel: str, trigger_turn_id: int, trigger_type: str | None) -> None:
    if trigger_type is None:
        return
    thread = Thread.of(trigger_channel, trigger_turn_id)
    if thread is None:
        return
    frame = TurnSignal(
        status="updated",
        thread_id=trigger_turn_id,
        type=trigger_type,
    )
    Websocket.send_to(thread.user_id, frame)
