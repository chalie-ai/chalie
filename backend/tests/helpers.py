from __future__ import annotations

import base64
import io
import sqlite3
import threading
import time
from datetime import datetime, timezone
from typing import cast
from unittest.mock import patch

from configs.channels.thread_gist import ThreadGistConfig
from contracts.constants.auth import MASTER_USER_ID
from flask.testing import FlaskClient
from models.provider_request import ProviderRequest
from models.provider_response import ProviderResponse
from models.scheduled_item import ScheduledItem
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


SCRIPTED_LABEL = ProviderResponse(text="<title>Scripted label</title>", model="scripted-label", tool_calls=None)

_LABEL_HEAD = ThreadGistConfig(MASTER_USER_ID).system_prompt.splitlines()[0]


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


def join_named(prefix: str) -> None:
    for thread in [t for t in threading.enumerate() if t.name.startswith(prefix)]:
        thread.join()


def create_schedule(client: FlaskClient) -> int:
    with patch("services.scheduler_service.embed_scheduled_item"):
        resp = client.post(
            "/api/scheduler/-1",
            json={
                "message": "say hi",
                "minute": "*",
                "hour": "*",
                "day": "*",
                "month": "*",
                "weekday": "*",
                "enabled": True,
                "channel": ScheduledItem.SCHEDULE_CHANNEL,
            },
        )
        assert resp.status_code == 201
        body = resp.get_json()
        assert isinstance(body, dict)
        result = body["result"]
        assert isinstance(result, dict)
        item_id = int(result["id"])
        join_named("scheduler-embed")
    return item_id
