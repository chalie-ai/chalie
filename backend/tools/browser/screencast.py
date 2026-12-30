# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import base64
import json
import logging
import time
from typing import TYPE_CHECKING

from simple_websocket import ConnectionClosed

from tools.browser.cdp import BrowserError, get, get_objects
from tools.browser.tabs import Tab
from tools.browser.text_focus import edit_field, focused_field

if TYPE_CHECKING:
    from simple_websocket import Server

logger = logging.getLogger(__name__)

_MIN_SIZE = 16
_MAX_SCALE = 2.0
_REPLY_TIMEOUT = 5.0
_IDLE_WAIT = 1.0
_PING_AFTER = 30.0
_KEY_DOWNS = frozenset({"keyDown", "rawKeyDown"})
_RELEASES = frozenset({"mouseReleased", "keyUp"})


class Viewer:
    """One socket watching *tab*. Driven by that socket's handler thread."""

    def __init__(self, tab: Tab) -> None:
        self.tab = tab
        self.gone = False
        self.keyboard = False
        self.tapped = False
        self.touched = -1
        self.checks = 0
        self.seq = 0
        self.clicks = self.keys = self.texts = 0

    def open(self) -> None:
        with self.tab.changed:
            self.tab.viewers += 1
            self.tab.frame = ""
            self.tab.restart_screencast()
        logger.info("[BROWSER] viewer connected tab=%s url=%s", self.tab.id, self.tab.url)

    def resize(self, width: int, height: int, scale: float) -> None:
        if self.tab.resize(max(_MIN_SIZE, width), max(_MIN_SIZE, height), min(scale, _MAX_SCALE)):
            self.tab.restart_screencast()

    def input(self, method: str, params: dict[str, object], touch: bool = False) -> None:
        kind = params.get("type")
        if method == "Input.dispatchMouseEvent" and kind == "mousePressed":
            self.clicks += 1
        elif method == "Input.dispatchKeyEvent" and kind in _KEY_DOWNS:
            self.keys += 1
        elif method == "Input.insertText":
            self.texts += 1
        if kind in _RELEASES and (touch or self.keyboard):
            commits = self.tab.commits
            try:
                self.tab.browser.send(method, params, session_id=self.tab.session_id, timeout=_REPLY_TIMEOUT)
            except BrowserError as e:
                logger.debug("[BROWSER] input to tab %s failed: %s", self.tab.id, e)
            with self.tab.changed:
                if touch:
                    self.tapped = True
                    self.touched = commits
                self.checks += 1
                self.tab.changed.notify_all()
            return
        self.tab.browser.post(method, params, session_id=self.tab.session_id)

    def edit(self, field_id: int, seq: int, start: int, end: int | None, text: str) -> None:
        self.texts += 1
        edit_field(self.tab, _REPLY_TIMEOUT, field_id, start, end, text)
        with self.tab.changed:
            self.seq = seq
            self.checks += 1
            self.tab.changed.notify_all()

    def close(self) -> None:
        with self.tab.changed:
            self.gone = True
            self.tab.viewers -= 1
            if self.tab.viewers == 0 and self.tab.live:
                self.tab.browser.post("Page.stopScreencast", session_id=self.tab.session_id)
            self.tab.changed.notify_all()
        logger.info("[BROWSER] viewer disconnected tab=%s url=%s clicks=%d keys=%d texts=%d",
                    self.tab.id, self.tab.url, self.clicks, self.keys, self.texts)


def stream(ws: Server, viewer: Viewer) -> None:
    tab = viewer.tab
    sent_frames = sent_metas = -1
    sent_focuses = tab.focuses
    sent_commits = tab.commits
    sent_checks = 0
    meta: dict[str, object] | None = None
    last_keyboard: dict[str, object] = {"type": "keyboard", "open": False, "field": None}
    last_sent = time.monotonic()
    try:
        while True:
            with tab.changed:
                tab.changed.wait_for(lambda: viewer.gone or not tab.live or tab.frames != sent_frames
                                     or tab.metas != sent_metas or tab.focuses != sent_focuses
                                     or tab.commits != sent_commits
                                     or viewer.checks != sent_checks, _IDLE_WAIT)
                if viewer.gone:
                    return
                live, frames, frame, metas = tab.live, tab.frames, tab.frame, tab.metas
                focuses = tab.focuses
                commits = tab.commits
                checks, tapped, seq = viewer.checks, viewer.tapped, viewer.seq
                viewer.tapped = False
            if not live:
                ws.send(json.dumps({"type": "closed"}))
                ws.close()
                return
            moved = metas != sent_metas
            if moved:
                sent_metas = metas
                current = _meta(tab, meta)
                if current != meta:
                    meta = current
                    ws.send(json.dumps(meta))
                    last_sent = time.monotonic()
            refocused = focuses != sent_focuses
            sent_focuses = focuses
            committed = commits != sent_commits
            sent_commits = commits
            new_frame = frames != sent_frames
            if new_frame:
                sent_frames = frames
                if frame:
                    ws.send(base64.b64decode(frame))
                    last_sent = time.monotonic()
            if checks != sent_checks or refocused or ((new_frame or moved or committed) and viewer.keyboard):
                sent_checks = checks
                asked = tapped or refocused
                field: dict[str, object] | None = None
                if viewer.touched == tab.commits and (asked or viewer.keyboard):
                    field = focused_field(tab, _REPLY_TIMEOUT, watch=asked)
                    if viewer.touched != tab.commits:
                        field = None
                keyboard: dict[str, object] = {"type": "keyboard", "open": field is not None,
                                               "field": {**field, "seq": seq} if field else None}
                if tapped or keyboard != last_keyboard:
                    last_keyboard = keyboard
                    ws.send(json.dumps(keyboard))
                    last_sent = time.monotonic()
                viewer.keyboard = field is not None
            if time.monotonic() - last_sent >= _PING_AFTER:
                ws.send(json.dumps({"type": "ping"}))
                last_sent = time.monotonic()
    except (ConnectionClosed, OSError) as e:
        logger.debug("[BROWSER] stream of tab %s ended: %s", tab.id, e)


def _meta(tab: Tab, last: dict[str, object] | None) -> dict[str, object]:
    back = last is not None and last["can_go_back"] is True
    forward = last is not None and last["can_go_forward"] is True
    try:
        history = tab.browser.send("Page.getNavigationHistory", session_id=tab.session_id, timeout=_REPLY_TIMEOUT)
        index, count = get(history, "currentIndex", int), len(get_objects(history, "entries"))
        back, forward = index > 0, index < count - 1
    except BrowserError as e:
        logger.debug("[BROWSER] no history for tab %s: %s", tab.id, e)
    return {"type": "meta", "width": tab.width, "height": tab.height, "url": tab.url, "title": tab.title,
            "can_go_back": back, "can_go_forward": forward}
