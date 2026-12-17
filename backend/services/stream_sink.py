from __future__ import annotations

import itertools
import re
import time
from typing import TYPE_CHECKING

from models.turn_signal import TurnSignal

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

_PARTIAL_TAG = re.compile(r"<(?:/?[A-Za-z][^<>]*|/)?\Z")


class StreamSink:
    """Turns provider stream deltas into throttled TurnSignal.streaming frames on the turn's channel."""

    _ids = itertools.count(1)
    _emit_interval_s = 0.2

    def __init__(self, mp: "MessageProcessor") -> None:
        self.mp = mp
        self.stream_id = 0
        self.text = ""
        self.thinking = ""
        self._sent_at = 0.0

    def start(self) -> None:
        self.stream_id = next(StreamSink._ids)
        self.text = ""
        self.thinking = ""
        self._emit(time.monotonic())

    def feed(self, text: str, thinking: str) -> None:
        now = time.monotonic()
        self.text += text
        self.thinking += thinking
        if now - self._sent_at >= StreamSink._emit_interval_s:
            self._emit(now)

    def _emit(self, now: float) -> None:
        self._sent_at = now
        text = _PARTIAL_TAG.sub("", self.text)
        self.mp.push_websocket(
            TurnSignal.streaming(
                self.mp, self.stream_id, self.mp.format_text(text), self.thinking
            )
        )
