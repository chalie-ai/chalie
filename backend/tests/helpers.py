from __future__ import annotations

import base64
import io
import sqlite3
import threading
import time
from datetime import datetime, timezone
from typing import cast

from configs.channels.thread_gist import ThreadGistConfig
from models.provider_request import ProviderRequest
from models.provider_response import ProviderResponse
from services.provider_api import ProviderApiRequest


def insert_scheduled_item(
    db: sqlite3.Connection,
    message: str = "Test reminder",
    start_at: str | None = None,
    cron_minute: str = "*",
    cron_hour: str = "*",
    cron_dom: str = "*",
    cron_month: str = "*",
    cron_dow: str = "*",
    enabled: int = 1,
    channel: str | None = "general",
    created_by_session: str | None = None,
    created_at: str | None = None,
) -> int:
    start_at = start_at or datetime.now(timezone.utc).isoformat()
    created_at = created_at or datetime.now(timezone.utc).isoformat()
    cur = db.execute(
        """
        INSERT INTO scheduled_items
          (message, start_at, cron_minute, cron_hour, cron_dom, cron_month, cron_dow,
           enabled, channel, created_by_session, created_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        """,
        (
            message, start_at, cron_minute, cron_hour, cron_dom, cron_month, cron_dow,
            enabled, channel, created_by_session, created_at,
        ),
    )
    db.commit()
    return cast(int, cur.lastrowid)


def blank_png_bytes() -> bytes:
    return base64.b64decode(
        b"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk"
        b"+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="
    )


def _ocrable_bytes(word: str, fmt: str) -> bytes:
    from PIL import Image, ImageDraw, ImageFont

    img = Image.new("RGB", (480, 160), "white")
    draw = ImageDraw.Draw(img)
    font: object = None
    for candidate in ("DejaVuSans-Bold.ttf", "Arial Bold.ttf", "DejaVuSans.ttf"):
        try:
            font = ImageFont.truetype(candidate, 72)
            break
        except OSError:
            continue
    draw.text((20, 40), word, fill="black", font=cast("ImageFont.FreeTypeFont | None", font) or ImageFont.load_default())
    buf = io.BytesIO()
    img.save(buf, format=fmt)
    return buf.getvalue()


def ocrable_png_bytes(word: str = "INVOICE") -> bytes:
    return _ocrable_bytes(word, "PNG")


def force_vision_provider(db: sqlite3.Connection, host: str = "http://127.0.0.1:1") -> int:
    from services.provider_db_service import ProviderDbService

    svc = ProviderDbService()
    provider = cast("dict[str, object]", svc.create_provider({
        "name": "probe-vision",
        "platform": "ollama",
        "model": "llava",
        "host": host,
        "api_key": "",
    }))
    pid = cast(int, provider["id"])
    db.execute("UPDATE providers SET supports_vision = 1 WHERE id = ?", (pid,))
    db.commit()
    svc.set_vision_provider(pid)
    return pid


SCRIPTED_LABEL = ProviderResponse(text="Scripted label", model="scripted-label", tool_calls=None)

_LABEL_HEAD = ThreadGistConfig().system_prompt.splitlines()[0]


def is_label_request(request: object) -> bool:
    if not isinstance(request, ProviderRequest | ProviderApiRequest):
        return False
    return request.system.startswith(_LABEL_HEAD)


_DRAIN_WAIT = 15.0


def drain_background_turns() -> None:
    deadline = time.monotonic() + _DRAIN_WAIT
    while pending := [
        t
        for t in threading.enumerate()
        if t.name == "thread-gist" or t.name.startswith("turn-")
    ]:
        if time.monotonic() >= deadline:
            names = sorted(t.name for t in pending)
            raise AssertionError(
                f"background turns still running after {_DRAIN_WAIT}s: {names}"
            )
        for t in pending:
            t.join(timeout=max(0.0, deadline - time.monotonic()))
