from __future__ import annotations

import logging
import threading

from configs.channels import ThreadGistConfig
from models.turn_signal import TurnSignal
from services.llm_service import _strip_think_blocks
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

    mp = MessageProcessor.process(
        ThreadGistConfig(),
        metadata={"trigger_channel": trigger_channel, "trigger_turn_id": trigger_turn_id},
    )
    return mp.result() or None


def _persist_gist(trigger_channel: str, trigger_turn_id: int, raw_gist: str) -> bool:
    from controllers.message_processor import MessageProcessor

    label = _strip_think_blocks(raw_gist)[0]
    if not label:
        logger.warning(
            "%s gist for %s turn=%s dropped — think-stripping emptied it: %r",
            _LOG_PREFIX, trigger_channel, trigger_turn_id, raw_gist[:120],
        )
        return False
    inert = MessageProcessor(ThreadGistConfig())
    return inert.gist_service.upsert(trigger_channel, trigger_turn_id, label)


def _run_gist_processor(
    trigger_channel: str, trigger_turn_id: int, trigger_type: str | None
) -> None:
    try:
        gist = generate_gist(trigger_channel, trigger_turn_id)
        if gist and _persist_gist(trigger_channel, trigger_turn_id, gist):
            _broadcast_updated(trigger_turn_id, trigger_type)
    except Exception as exc:
        logger.warning("%s processor failed: %s", _LOG_PREFIX, exc)


def _broadcast_updated(trigger_turn_id: int, trigger_type: str | None) -> None:
    if trigger_type is None:
        return
    frame = TurnSignal(
        status="updated",
        thread_id=trigger_turn_id,
        type=trigger_type,
    )
    Websocket.broadcast(frame)
