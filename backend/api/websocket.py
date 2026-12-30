import json
import logging
import threading
import uuid
from typing import TYPE_CHECKING, cast
from urllib.parse import urlsplit

from pydantic import ValidationError
from simple_websocket import Server as _WS

from api import _deployment_origins
from api.request.browser import (
    BrowserEditInput,
    BrowserKeyInput,
    BrowserMouseInput,
    BrowserSizeInput,
    BrowserTextInput,
    BrowserWheelInput,
    browser_input,
)
from models.ws_message import WsMessage
from services.websocket import Websocket, _WebSocket
from tools.browser import tabs
from tools.browser.screencast import Viewer, stream
from utils.logger import set_correlation_id

if TYPE_CHECKING:
    from flask import Request
    from flask_sock import Sock

logger = logging.getLogger(__name__)


def _validate_url_token(flask_request: object) -> tuple[str, int | None]:
    from flask import Request
    from services.auth_token_service import AuthTokenService
    from services.vault_service import get_vault_service

    raw = cast(Request, flask_request).args.get("access_token") or ""
    user_id = AuthTokenService().validate_access(raw) if raw else None
    if user_id is None:
        return "invalid", None
    if not get_vault_service().is_unlocked():
        return "vault_locked", user_id
    return "ok", user_id


def _auth_error_message(status: str) -> str:
    return "vault_locked" if status == "vault_locked" else "Unauthorized"


def _ws_handler(ws: object) -> None:
    from flask import request as flask_request

    ws_typed = cast(_WS, ws)

    status, user_id = _validate_url_token(flask_request)
    if status != "ok" or user_id is None:
        try:
            ws_typed.send(json.dumps({"type": "error", "message": _auth_error_message(status)}))
        except Exception:
            pass
        try:
            ws_typed.close()
        except Exception as exc:
            logger.debug("[WS] Close after auth failure failed: %s", exc)
        return

    connection_id = str(uuid.uuid4())
    set_correlation_id(connection_id)
    logger.debug("[WS] Connection established", extra={"connection_id": connection_id})

    socket = cast(_WebSocket, ws)
    Websocket._connect(socket, user_id)

    try:
        while True:
            raw = ws_typed.receive(timeout=60)
            if raw is None:
                Websocket.send(socket, WsMessage(type="ping"))
                continue
    except Exception as exc:
        logger.debug("[WS] Connection closed: %s", exc)
    finally:
        Websocket._disconnect(socket)


_CLOSE_FORBIDDEN = 4403
_CLOSE_UNKNOWN_TAB = 4404
_RECEIVE_POLL = 1.0

_CTRL, _META, _SHIFT = 2, 4, 8
_BUTTONS = {"left": 1, "right": 2, "middle": 4, "none": 0}
_EDIT_COMMANDS = {("a", False): "selectAll", ("z", False): "undo", ("z", True): "redo", ("y", False): "redo"}


def _allowed_origin(flask_request: "Request") -> bool:
    origin = flask_request.headers.get("Origin")
    if origin is None:
        return True
    origin = origin.lower()
    return (urlsplit(origin).netloc == flask_request.host.lower()
            or origin in (allowed.lower() for allowed in _deployment_origins()))


def _ws_browser_handler(ws: object, tab_id: str) -> None:
    from flask import request as flask_request

    ws_typed = cast(_WS, ws)
    status, user_id = _validate_url_token(flask_request)
    if status != "ok" or user_id is None:
        ws_typed.send(json.dumps({"type": "error", "message": _auth_error_message(status)}))
        ws_typed.close(reason=_CLOSE_FORBIDDEN, message="Unauthorized")
        return
    if not _allowed_origin(flask_request):
        ws_typed.send(json.dumps({"type": "error", "message": "Forbidden origin"}))
        ws_typed.close(reason=_CLOSE_FORBIDDEN, message="Forbidden origin")
        return
    tab = tabs.get(tab_id)
    if tab is None:
        ws_typed.send(json.dumps({"type": "closed"}))
        ws_typed.close(reason=_CLOSE_UNKNOWN_TAB, message="No such tab")
        return

    viewer = Viewer(tab)
    viewer.open()
    socket = cast(_WebSocket, ws)
    Websocket._connect(socket, user_id)
    sender = threading.Thread(target=stream, args=(ws_typed, viewer), name=f"browser-stream-{tab_id[:8]}",
                              daemon=True)
    sender.start()
    try:
        while sender.is_alive():
            raw = ws_typed.receive(timeout=_RECEIVE_POLL)
            if raw is not None:
                _forward(viewer, raw)
    finally:
        Websocket._disconnect(socket)
        viewer.close()
        sender.join()


def _forward(viewer: Viewer, raw: str | bytes) -> None:
    try:
        message = browser_input.validate_json(raw)
    except ValidationError as e:
        details = "; ".join(f"{'.'.join(str(part) for part in err['loc'])}: {err['msg']}"
                            for err in e.errors(include_url=False, include_input=False))
        logger.warning("[BROWSER] dropped a malformed input message for tab %s: %s", viewer.tab.id, details)
        return
    if isinstance(message, BrowserSizeInput):
        viewer.resize(int(message.width), int(message.height), message.scale)
        return
    if isinstance(message, BrowserEditInput):
        viewer.edit(message.id, message.seq, message.start, message.end, message.text)
        return
    viewer.input(*_cdp_input(message), touch=isinstance(message, BrowserMouseInput) and message.touch)


def _cdp_input(message: BrowserMouseInput | BrowserWheelInput | BrowserKeyInput | BrowserTextInput,
               ) -> tuple[str, dict[str, object]]:
    if isinstance(message, BrowserMouseInput):
        return "Input.dispatchMouseEvent", {
            "type": message.event, "x": message.x, "y": message.y, "button": message.button,
            "buttons": 0 if message.event == "mouseReleased" else _BUTTONS[message.button],
            "clickCount": message.click_count, "modifiers": message.modifiers,
        }
    if isinstance(message, BrowserKeyInput):
        return "Input.dispatchKeyEvent", _key_event(message)
    if isinstance(message, BrowserTextInput):
        return "Input.insertText", {"text": message.text}
    return "Input.dispatchMouseEvent", {
        "type": "mouseWheel", "x": message.x, "y": message.y, "deltaX": message.delta_x,
        "deltaY": message.delta_y, "modifiers": message.modifiers,
    }


def _key_event(message: BrowserKeyInput) -> dict[str, object]:
    params: dict[str, object] = {"key": message.key, "code": message.code,
                                 "windowsVirtualKeyCode": message.key_code, "modifiers": message.modifiers}
    if message.event == "keyUp":
        return {"type": "keyUp", **params}
    command = None
    if message.modifiers & (_CTRL | _META):
        command = _EDIT_COMMANDS.get((message.key.lower(), bool(message.modifiers & _SHIFT)))
    if command is not None:
        return {"type": "rawKeyDown", **params, "commands": [command]}
    if message.text:
        return {"type": "keyDown", **params, "text": message.text}
    return {"type": "rawKeyDown", **params}


def register_websocket(sock: "Sock") -> None:
    def ws_handler(ws: object) -> None:
        _ws_handler(ws)

    def ws_browser_handler(ws: object, tab_id: str) -> None:
        _ws_browser_handler(ws, tab_id)

    sock.route('/ws')(ws_handler)
    sock.route('/ws/browser/<tab_id>')(ws_browser_handler)
