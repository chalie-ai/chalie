
from __future__ import annotations

import html
import json
import socket
import sqlite3
import threading
import time
from collections.abc import Callable, Iterator
from contextlib import contextmanager, suppress
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Protocol, cast
from urllib.parse import parse_qs, urlsplit

import pytest
from flask import Flask
from flask.testing import FlaskClient
from simple_websocket import Client, ConnectionClosed
from werkzeug.serving import make_server

from configs.channels.browser_agent import BrowserAgentConfig
from configs.enums.policy_channel import PolicyChannel
from contracts.constants.auth import MASTER_USER_ID
from controllers.message_processor import MessageProcessor
from services.auth_token_service import AuthTokenService
from services.file_mapper_service import FileMapperService
from services.wrapper_auth_service import WrapperAuthService
from tools.browser import pool, session, tabs
from tools.browser.tabs import Tab

FORM_INPUT = (170, 40)
FORM_BUTTON = (120, 125)
FORM_BACKGROUND = (0, 128, 255)

_CLOSE_WAIT = 10.0
_TICK_WAIT = 15.0
_PAINTS_PER_TICK = 10

_PAGES = {
    "/a": "<title>Page A</title><p>first page</p>",
    "/b": "<title>Page B</title><p>second page</p>",
    "/once": '<title>Once</title><p>once</p><script>if (!sessionStorage.r) { sessionStorage.r = "1"; location.reload(); }</script>',
    "/form": """<title>Form</title>
<style>
  body { margin: 0; background: rgb(0, 128, 255); }
  input, button { position: fixed; left: 20px; margin: 0; box-sizing: border-box; }
</style>
<form action="/echo">
  <input name="q" style="top: 20px; width: 300px; height: 40px">
  <button style="top: 100px; width: 200px; height: 50px">Send</button>
</form>""",
    "/opener": """<title>Opener</title>
<button style="position: fixed; left: 20px; top: 100px; width: 200px; height: 50px; margin: 0"
        onclick="window.open('/b')">Open page B</button>""",
    "/anim": f"""<title>Moving</title>
<canvas id="c" width="1280" height="720"></canvas>
<script>
  const pen = document.getElementById('c').getContext('2d');
  let n = 0;
  (function paint() {{
    n += 1;
    pen.fillStyle = `rgb(${{n % 256}}, ${{(n * 7) % 256}}, 90)`;
    pen.fillRect(0, 0, 1280, 720);
    if (n % {_PAINTS_PER_TICK} === 0) fetch('/tick');
    requestAnimationFrame(paint);
  }})();
</script>""",
}


class Site(ThreadingHTTPServer):

    def __init__(self) -> None:
        super().__init__(("127.0.0.1", 0), _SiteHandler)
        self.url = f"http://127.0.0.1:{self.server_address[1]}"
        self.changed = threading.Condition()
        self.visits = 0
        self.ticks = 0
        self.echoed: list[str] = []

    def ticked(self, count: int) -> bool:
        with self.changed:
            goal = self.ticks + count
            return self.changed.wait_for(lambda: self.ticks >= goal, _TICK_WAIT)


class _SiteHandler(BaseHTTPRequestHandler):
    def do_GET(self) -> None:
        site = cast(Site, self.server)
        url = urlsplit(self.path)
        extra: list[tuple[str, str]] = []
        page = _PAGES.get(url.path)
        if url.path == "/tick":
            with site.changed:
                site.ticks += 1
                site.changed.notify_all()
            self.send_response(204)
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            return
        if url.path == "/count":
            with site.changed:
                site.visits += 1
                page = f"<title>Visit {site.visits}</title>"
        elif url.path == "/echo":
            sent = parse_qs(url.query).get("q", [""])[0]
            with site.changed:
                site.echoed.append(sent)
            page = f"<title>Echo: {html.escape(sent)}</title>"
        elif url.path == "/login":
            extra.append(("Set-Cookie", "sid=signed-in; Max-Age=3600; Path=/"))
            page = "<title>Signed in</title>"
        elif url.path == "/whoami":
            cookie = self.headers.get("Cookie")
            page = f"<title>{html.escape(cookie) if cookie else 'No cookie'}</title>"
        self.send_response(200 if page else 404)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Cache-Control", "no-store")
        for name, value in extra:
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write((page or "<title>Missing</title>").encode())

    def log_message(self, format: str, *args: object) -> None:  # noqa: A002 — the base class's name
        pass


@contextmanager
def running_site() -> Iterator[Site]:
    site = Site()
    thread = threading.Thread(
        target=site.serve_forever, name="browser-site", daemon=True
    )
    thread.start()
    try:
        yield site
    finally:
        site.shutdown()
        site.server_close()
        thread.join(timeout=5)


def use_own_data_dir(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(FileMapperService, "_DATA_DIR", tmp_path / "data")


def close_sessions() -> None:
    for key in list(session._SESSIONS):
        session.close_session(key)


def close_all() -> None:
    close_sessions()
    pool.get_pool().execute(pool._close)


@contextmanager
def isolated_browser(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Iterator[Path]:
    use_own_data_dir(tmp_path, monkeypatch)
    try:
        pool.get_pool().execute(pool._close)
        yield FileMapperService.get_browser_profile_path()
    finally:
        close_all()


@pytest.fixture
def browser_data(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Iterator[Path]:
    with isolated_browser(tmp_path, monkeypatch) as profile:
        yield profile


@pytest.fixture
def site() -> Iterator[Site]:
    with running_site() as running:
        yield running


@pytest.fixture
def app(db: sqlite3.Connection, browser_data: Path) -> Flask:
    from api import create_app  # noqa: PLC0415 — built per test, on the test's database

    built = create_app()
    built.config["TESTING"] = True
    return built


@pytest.fixture
def user(app: Flask) -> tuple[FlaskClient, str]:
    return signed_in(app)


def launches() -> int:
    return cast(int, pool.get_pool().status()["browser_launches"])


@contextmanager
def live_server(app: Flask) -> Iterator[str]:
    server = make_server("127.0.0.1", 0, app, threaded=True)
    thread = threading.Thread(target=server.serve_forever, name="live-app", daemon=True)
    thread.start()
    try:
        yield f"127.0.0.1:{server.server_port}"
    finally:
        server.shutdown()
        thread.join(timeout=5)
        server.server_close()


def signed_in(app: Flask) -> tuple[FlaskClient, str]:
    token = str(AuthTokenService().issue(MASTER_USER_ID)["access_token"])
    client = app.test_client()
    client.environ_base["HTTP_AUTHORIZATION"] = f"Bearer {token}"
    return client, token


def listed(client: FlaskClient) -> list[dict[str, object]]:
    response = client.get("/api/browser/tabs")
    assert response.status_code == 200, response.data
    body = cast("dict[str, dict[str, list[dict[str, object]]]]", response.get_json())
    return body["result"]["tabs"]


def open_user_tab(client: FlaskClient, url: str, title: str) -> Tab:
    response = client.post("/api/browser/tabs", json={"url": url})
    assert response.status_code == 201, response.data
    created = cast("dict[str, dict[str, dict[str, object]]]", response.get_json())
    tab = tabs.get(str(created["result"]["tab"]["id"]))
    assert tab is not None, "the new tab is not open"
    assert wait_for(tab, lambda: tab.title == title), (tab.url, tab.title)
    return tab


def run_opens(
    url: str, origin: dict[str, object] | None = None
) -> tuple[MessageProcessor, Tab]:
    metadata: dict[str, object] = {} if origin is None else {"origin": origin}
    run = MessageProcessor(
        BrowserAgentConfig(MASTER_USER_ID, PolicyChannel.CHAT), raw_input="browse", metadata=metadata
    )
    run.active_tools = list(run.config.always_available or [])
    rendered = run.dispatch_service.dispatch("browser", {"action": "open", "url": url})
    assert "status=success" in rendered.splitlines()[0], rendered
    tab = session.run_tab(run.uid or 0)
    assert tab is not None, "the run's page is not open"
    return run, tab


def bearer_header() -> dict[str, str]:
    raw, _wrapper_id = WrapperAuthService().create_token(name="external agent")
    return {"Authorization": f"Bearer {raw}"}


class StreamSocket(Protocol):

    sock: socket.socket

    def send(self, data: str | bytes) -> None: ...

    def receive(self, timeout: float | None = None) -> str | bytes | None: ...

    def close(self, reason: int | None = None, message: str | None = None) -> None: ...


@contextmanager
def stream_socket(
    host: str, tab_id: str, token: str = "", headers: dict[str, str] | None = None
) -> Iterator[StreamSocket]:
    url = f"ws://{host}/ws/browser/{tab_id}"
    if token:
        url = f"{url}?access_token={token}"
    ws = cast(StreamSocket, Client.connect(url, headers=headers))
    try:
        yield ws
    finally:
        with suppress(ConnectionClosed):
            ws.close()
        ws.sock.close()


def closing_code(ws: StreamSocket) -> tuple[list[str | bytes], int]:
    received: list[str | bytes] = []
    deadline = time.monotonic() + _CLOSE_WAIT
    while time.monotonic() < deadline:
        try:
            message = ws.receive(timeout=max(0.0, deadline - time.monotonic()))
        except ConnectionClosed as closed:
            return received, int(closed.reason)
        if message is not None:
            received.append(message)
    raise AssertionError(f"the server never closed the socket; it sent {received!r}")


def receive_until(
    ws: StreamSocket, want: Callable[[str | bytes], bool], timeout: float = 15.0
) -> str | bytes:
    skipped: list[str | bytes] = []
    deadline = time.monotonic() + timeout
    while (left := deadline - time.monotonic()) > 0:
        message = ws.receive(timeout=left)
        if message is not None:
            if want(message):
                return message
            skipped.append(
                message if isinstance(message, str) else f"<{len(message)} bytes>"
            )
    raise AssertionError(f"no wanted message within {timeout}s; got {skipped!r}")


def as_frame(message: str | bytes, kind: str) -> dict[str, object] | None:
    if isinstance(message, bytes):
        return None
    payload = cast("dict[str, object]", json.loads(message))
    return payload if payload.get("type") == kind else None


@contextmanager
def main_socket(host: str, token: str) -> Iterator[StreamSocket]:
    ws = cast(
        StreamSocket, Client.connect(f"ws://{host}/ws?access_token={token}")
    )
    try:
        deadline = time.monotonic() + 10.0
        while as_frame(ws.receive(timeout=0.1) or b"", "browser_tabs_changed") is None:
            if time.monotonic() > deadline:
                raise AssertionError("the main socket never received a broadcast")
            tabs.announce()
        yield ws
    finally:
        with suppress(ConnectionClosed):
            ws.close()
        ws.sock.close()


def wait_for(tab: Tab, done: Callable[[], bool], timeout: float = 15.0) -> bool:
    with tab.changed:
        return tab.changed.wait_for(done, timeout)
