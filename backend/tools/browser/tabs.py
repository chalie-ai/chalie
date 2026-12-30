# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import logging
import threading
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from typing import TYPE_CHECKING, Callable, Literal

from models.ws_message import WsMessage
from services.ask_user import AskReply, AskUser, HandoffAsk, Origin
from services.websocket import Websocket
from tools.browser.cdp import Browser, BrowserError, Event, get_dict, site
from tools.browser.text_focus import FOCUS_SIGNAL

if TYPE_CHECKING:
    from tools.browser.session import PageSession

logger = logging.getLogger(__name__)

Opener = Literal["chalie", "user"]

VIEWPORT_WIDTH = 1280
VIEWPORT_HEIGHT = 720

_QUALITY = 60
_GONE = frozenset({"Target.targetDestroyed", "Target.targetCrashed", "Target.detachedFromTarget"})
_LOADED = frozenset({"Page.domContentEventFired", "Page.loadEventFired"})
_PARK_POLL = 0.25
_INFO_TIMEOUT = 5.0
_PAGE = "page"


@dataclass(frozen=True)
class CertBlock:
    """The page a tab was sent to, refused for its certificate: the site, the browser's error
    code (``ERR_CERT_…``), the url refused and the loader of the navigation it ended."""

    host: str
    port: int
    error: str
    url: str
    loader: str

    def to_dict(self) -> dict[str, object]:
        return {"host": self.host, "port": self.port, "error": self.error, "url": self.url}


class Tab:
    """One open page. ``changed`` is notified on every new frame, meta change or close."""

    def __init__(self, page: PageSession, browser: Browser, target_id: str, session_id: str,
                 opener: Opener, origin: dict[str, object] | None) -> None:
        self.page = page
        self.browser = browser
        self.id = target_id
        self.session_id = session_id
        self.opener: Opener = opener
        self.origin = origin
        self.url = ""
        self.title = ""
        self.viewers = 0
        self.frame = ""
        self.frames = 0
        self.metas = 0
        self.focuses = 0
        self.width, self.height = VIEWPORT_WIDTH, VIEWPORT_HEIGHT
        self.scale = 1.0
        self.closed = False
        self.changed = threading.Condition()
        self.focus_check = threading.Lock()
        self.commits = 0
        self.committed = ""
        self.cause: str | None = None
        self.acting: str | None = None
        self.document = ("", "")
        self.blocked: CertBlock | None = None

    @property
    def live(self) -> bool:
        return not self.closed and self.browser.connected

    def describe(self, url: str, title: str) -> None:
        with self.changed:
            if (url, title) == (self.url, self.title):
                return
            self.url, self.title = url, title
            self.metas += 1
            self.changed.notify_all()
        announce()

    def resize(self, width: int, height: int, scale: float) -> bool:
        with self.changed:
            if (width, height, scale) == (self.width, self.height, self.scale):
                return False
            self.browser.post("Emulation.setDeviceMetricsOverride",
                              {"width": width, "height": height, "deviceScaleFactor": scale, "mobile": False},
                              session_id=self.session_id)
            self.width, self.height, self.scale = width, height, scale
            self.metas += 1
            self.changed.notify_all()
        return True

    def restart_screencast(self) -> None:
        self.browser.post("Page.stopScreencast", session_id=self.session_id)
        self.browser.post("Page.startScreencast", {"format": "jpeg", "quality": _QUALITY},
                          session_id=self.session_id)

    def unblock(self) -> None:
        if self.blocked is not None:
            self.blocked = None
            announce()

    def expect(self, cause: str) -> None:
        self.cause = cause

    def close(self, by: str = "browser") -> None:
        with self.changed:
            if self.closed:
                return
            self.closed = True
            self.changed.notify_all()
        logger.info("[BROWSER] tab closed tab=%s url=%s opener=%s by=%s", self.id, self.url, self.opener, by)
        _unregister(self)

    def observe(self, event: Event) -> None:
        params = event.params
        if event.method == "Page.screencastFrame":
            self.browser.post("Page.screencastFrameAck", {"sessionId": params.get("sessionId")},
                              session_id=self.session_id)
            data = params.get("data")
            if isinstance(data, str):
                with self.changed:
                    self.frame = data
                    self.frames += 1
                    self.changed.notify_all()
            return
        if event.method == "Page.frameRequestedNavigation":
            if (params.get("frameId") == self.id and params.get("disposition") == "currentTab"
                    and self.cause is None):
                self.cause = f"{_PAGE} ({params.get('reason', 'unknown')})"
            return
        if event.method == "Page.frameNavigated":
            frame = params.get("frame")
            if isinstance(frame, dict) and frame.get("id") == self.id:
                self._committed(frame)
                self.unblock()
            return
        if event.method == "Network.requestWillBeSent":
            request = params.get("request")
            if params.get("type") == "Document" and params.get("frameId") == self.id and isinstance(request, dict):
                self.document = (str(params.get("loaderId", "")), str(request.get("url", "")))
            return
        if event.method == "Security.certificateError":
            self._refused(str(params.get("requestURL", "")), str(params.get("errorType", "")))
            return
        if event.method == "Runtime.bindingCalled":
            if params.get("name") == FOCUS_SIGNAL:
                with self.changed:
                    self.focuses += 1
                    self.changed.notify_all()
            return
        info = params.get("targetInfo")
        if event.method == "Target.targetInfoChanged" and isinstance(info, dict) and info.get("targetId") == self.id:
            url, title = info.get("url"), info.get("title")
            self.describe(url if isinstance(url, str) else "", title if isinstance(title, str) else "")
            with self.changed:
                if self.viewers and info.get("attached"):
                    self.restart_screencast()
                    self.metas += 1
                    self.changed.notify_all()
        elif event.method in _LOADED:
            _worker.submit(self._refresh)
        elif event.method in _GONE and (params.get("targetId") == self.id or params.get("sessionId") == self.session_id):
            self.close()

    def _committed(self, frame: dict[str, object]) -> None:
        unreachable = frame.get("unreachableUrl")
        to = f"{unreachable} (did not load)" if unreachable else str(frame.get("url", ""))
        by = self.cause or _PAGE
        if self.acting and by.startswith(_PAGE):
            by = f"{by} during verb {self.acting}"
        logger.info("[BROWSER] navigation tab=%s from=%s to=%s by=%s", self.id, self.committed, to, by)
        self.committed, self.cause = to, None
        with self.changed:
            self.commits += 1
            self.changed.notify_all()

    def _refused(self, url: str, error: str) -> None:
        loader, document = self.document
        where = site(url)
        if url != document or self.browser.allows(where):
            return
        self.blocked = CertBlock(where[0], where[1], error, url, loader)
        logger.info("[BROWSER] certificate refused tab=%s url=%s error=%s", self.id, url, error)
        announce()

    def _refresh(self) -> None:
        if not self.live:
            return
        try:
            info = get_dict(self.browser.send("Target.getTargetInfo", {"targetId": self.id},
                                              timeout=_INFO_TIMEOUT), "targetInfo")
        except BrowserError as e:
            logger.debug("[BROWSER] no target info for tab %s: %s", self.id, e)
            return
        self.describe(str(info.get("url", "")), str(info.get("title", "")))

    def to_dict(self) -> dict[str, object]:
        return {
            "id": self.id,
            "url": self.url,
            "title": self.title,
            "opener": self.opener,
            "origin": self.origin,
            "certificate_error": blocked.to_dict() if (blocked := self.blocked) is not None else None,
        }


_lock = threading.Lock()
_tabs: dict[str, Tab] = {}
MAX_TABS = 5


class TabLimitError(BrowserError):
    """The browser already holds the most tabs it allows."""


def register(tab: Tab) -> None:
    with _lock:
        if tab.closed:
            return
        _tabs[tab.id] = tab
    announce()


def _unregister(tab: Tab) -> None:
    with _lock:
        if _tabs.get(tab.id) is not tab:
            return
        del _tabs[tab.id]
    announce()


def drop(browser: Browser) -> None:
    with _lock:
        gone = [tab for tab in _tabs.values() if tab.browser is browser]
    for tab in gone:
        tab.close()


def get(tab_id: str) -> Tab | None:
    with _lock:
        tab = _tabs.get(tab_id)
    return tab if tab is not None and tab.live else None


def listing() -> list[dict[str, object]]:
    with _lock:
        tabs = list(_tabs.values())
    return [tab.to_dict() for tab in tabs if tab.live]


def busy() -> bool:
    with _lock:
        tabs = list(_tabs.values())
    return any(
        tab.live and (tab.viewers or tab.opener == "user" or AskUser.open_handoff_on(tab.id))
        for tab in tabs
    )


def full() -> bool:
    with _lock:
        tabs = list(_tabs.values())
    return sum(1 for tab in tabs if tab.live) >= MAX_TABS


def hand_off(tab: Tab, reason: str, origin: dict[str, object] | None, should_stop: Callable[[], bool]) -> bool:
    done = threading.Event()
    outcome: dict[str, bool] = {}

    def on_reply(reply: AskReply) -> None:
        outcome["finished"] = reply.answered
        done.set()

    ask = HandoffAsk(
        tab_id=tab.id,
        reason=reason,
        origin=None if origin is None else Origin.model_validate(origin),
    )
    ask_id = AskUser.handoff(ask, on_reply)
    logger.info("[BROWSER] hand-off started tab=%s url=%s ask_id=%s reason=%s", tab.id, tab.url, ask_id, reason)
    how = "failed"
    try:
        while not done.wait(_PARK_POLL):
            if should_stop():
                how = "stopped"
                AskUser.cancel(ask_id)
            elif not tab.live:
                how = "tab closed"
                AskUser.cancel(ask_id)
        if outcome["finished"]:
            how = "done"
        elif how == "failed":
            how = "dismissed"
        return outcome["finished"]
    finally:
        AskUser.cancel(ask_id)
        logger.info("[BROWSER] hand-off ended tab=%s url=%s ask_id=%s how=%s", tab.id, tab.url, ask_id, how)


_worker = ThreadPoolExecutor(max_workers=1, thread_name_prefix="browser-tabs")
_announce_lock = threading.Lock()
_announce_queued = False


def announce() -> None:
    global _announce_queued
    with _announce_lock:
        if _announce_queued:
            return
        _announce_queued = True
    _worker.submit(_send_changed)


def _send_changed() -> None:
    global _announce_queued
    with _announce_lock:
        _announce_queued = False
    try:
        Websocket.broadcast_all(WsMessage(type="browser_tabs_changed"))
    except Exception:
        logger.exception("[BROWSER] browser_tabs_changed broadcast failed")
