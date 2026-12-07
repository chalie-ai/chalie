
from __future__ import annotations

import json
import logging
import mimetypes
import os
import sqlite3
import urllib.parse
from typing import cast

from abilities._registry import AbilityRegistry
from abilities.browser import BrowserAbility
from abilities.subtask import reply_from, speaker
from abilities.web_browse import WebBrowseAbility
from services.ask_user import AskUser, Origin
from services.database import Database
from services.dispatch_service import DispatchService
from services.file_mapper_service import FileMapperService
from services.locale_service import CHAT_TIMESTAMP_FMT, format_date
from services.rich_media_parser import parse as _parse_rich_media
from services.time_utils import parse_utc
from services.turn_compaction_service import COMPACTIONS
from configs.channels import config_for
from models.plan_task import PlanTask
from models.thread import Thread
from models.tool_call import ToolCall
from models.transcript import Transcript
from models.transcript_thinking import TranscriptThinking
from models.turn_execution import TurnExecution
from models.voice_transcript import VoiceTranscript

logger = logging.getLogger(__name__)

_TYPE = "user"
_PREVIEW_CHARS = 200


def _fetch_tool_calls_for_transcripts(transcript_ids: list[int]) -> list[dict[str, object]]:
    if not transcript_ids:
        return []
    tc_rows = ToolCall.by_transcripts(transcript_ids)
    return [
        {
            "id": tc.id,
            "transcript_id": tc.transcript_id,
            "tool_name": tc.tool_name,
            "params": json.loads(tc.params),
            "result": tc.result or "",
            "summary": tc.summary or "",
            "created_at": tc.created_at,
            "ended_at": tc.ended_at,
            "state": tc.state,
        }
        for tc in tc_rows
    ]


def attachment_of(relpath: str) -> dict[str, object] | None:
    abs_path = os.path.join(str(FileMapperService.get_documents_path()), relpath)
    if not os.path.exists(abs_path):
        return None
    mime = mimetypes.guess_type(relpath)[0] or ""
    return {
        "filename": os.path.basename(relpath),
        "mime_type": mime,
        "is_image": mime.startswith("image/"),
        "url": f"/api/files/preview/{urllib.parse.quote(relpath)}",
    }


def _fetch_attachments_for_transcripts(conn: sqlite3.Connection, transcript_ids: list[int]) -> dict[int, list[dict[str, object]]]:
    if not transcript_ids:
        return {}
    placeholders = ",".join("?" * len(transcript_ids))
    rows = conn.execute(
        f"SELECT transcript_id, path FROM transcript_files "
        f"WHERE transcript_id IN ({placeholders}) "
        f"ORDER BY rowid",
        tuple(transcript_ids),
    ).fetchall()
    by_id: dict[int, list[dict[str, object]]] = {}
    for tid, relpath in rows:
        attachment = attachment_of(relpath)
        if attachment is not None:
            by_id.setdefault(cast("int", tid), []).append(attachment)
    return by_id


def _group_calls_by_transcript(calls: list[dict[str, object]]) -> dict[int, list[dict[str, object]]]:
    by_transcript: dict[int, list[dict[str, object]]] = {}
    for c in calls:
        by_transcript.setdefault(cast("int", c["transcript_id"]), []).append(c)
    return by_transcript


def _base_message(r: dict[str, object]) -> dict[str, object]:
    return {
        "id": str(cast("int", r['id'])),
        "role": r['role'],
        "content": r['content'] or "",
        "timestamp": format_date(cast("str", r['created_at']), CHAT_TIMESTAMP_FMT, for_ui=True) or "",
        "created_at": parse_utc(cast("str", r['created_at'])).isoformat(),
        "turn_id": r['turn_id'],
    }


def _apply_user_fields(msg: dict[str, object], r: dict[str, object], attachments_by_id: dict[int, list[dict[str, object]]]) -> None:
    msg["joined"] = bool(r['joined'])
    attachments = attachments_by_id.get(cast("int", r['id']))
    if attachments:
        msg["attachments"] = attachments
    row = Transcript(**r)
    origin = reply_from(row.tool_call_id, row.channel)
    if origin is not None:
        msg["reply_from"] = origin
        return
    label = speaker(row, interface=True)
    if label is not None:
        msg["speaker"] = label


def _tool_call_chips(
    own_calls: list[dict[str, object]], delegates: dict[int, dict[str, object]],
) -> list[dict[str, object]]:
    return [
        {
            "id": c["id"],
            "tool_name": c["tool_name"],
            "params": c["params"],
            "summary": c["summary"],
            "state": c["state"],
            "ended_at": c["ended_at"],
            "delegate": delegates.get(cast("int", c["id"])),
        }
        for c in own_calls
        if c["tool_name"] not in COMPACTIONS
    ]


def _end_state(latest: TurnExecution | None) -> dict[str, bool]:
    return {
        "crashed": bool(latest and latest.state == TurnExecution.CRASHED),
        "cancelled": bool(latest and latest.state == TurnExecution.CANCELLED),
    }


def _delegates(calls: list[dict[str, object]]) -> dict[int, dict[str, object]]:
    delegates = Transcript.delegate_turns({
        cast("int", c["id"]): (cast("str", c["created_at"]), cast("str | None", c["ended_at"]))
        for c in calls
        if AbilityRegistry.is_watchable_delegate(cast("str", c["tool_name"]))
    })
    for entry in delegates.values():
        channel, turn_id = cast("str", entry["channel"]), cast("int", entry["turn_id"])
        entry["working"] = TurnExecution.open_turn(channel, turn_id) is not None
        entry.update(_end_state(TurnExecution.latest(channel, turn_id)))
    return delegates


def _browser_page(call: ToolCall) -> dict[str, str] | None:
    if not call.result:
        url = json.loads(call.params).get("url")
        return {"url": url, "title": ""} if isinstance(url, str) and url else None
    try:
        url, title = DispatchService.read_browser_page(call.result)
    except ValueError as exc:
        logger.warning("[TurnSerializerService.tool_call] browser result unreadable, no page listed: call=%s: %s",
                       call.id, exc)
        return None
    return {"url": url, "title": title} if url else None


def _pages(call: ToolCall, delegate: dict[str, object] | None) -> list[dict[str, str]]:
    if call.tool_name == BrowserAbility.NAME:
        page = _browser_page(call)
        return [page] if page else []
    if call.tool_name != WebBrowseAbility.NAME or delegate is None:
        return []
    pages: list[dict[str, str]] = []
    for child in ToolCall.by_turn(cast("str", delegate["channel"]), cast("int", delegate["turn_id"])):
        if child.tool_name != BrowserAbility.NAME:
            continue
        page = _browser_page(child)
        if page and (not pages or pages[-1]["url"] != page["url"]):
            pages.append(page)
    return pages


def _apply_assistant_fields(
    msg: dict[str, object],
    cycle_calls: list[dict[str, object]],
) -> None:
    content = msg["content"]
    segments = _parse_rich_media(str(content), cycle_calls)
    if not segments and content:
        segments = [{"type": "text", "content": content}]
    msg["segments"] = segments


def _voice_states(rows: list[dict[str, object]]) -> dict[int, str]:
    settled_ids = [
        cast("int", r["id"]) for r in rows
        if r["role"] == "assistant" and r["settled"]
    ]
    return {
        row.transcript_id: "ready" if row.file_path is not None else "failed"
        for row in VoiceTranscript.for_transcripts(settled_ids)
    }


def _thinking_states(rows: list[dict[str, object]]) -> dict[int, list[dict[str, object]]]:
    all_ids = [cast("int", r["id"]) for r in rows]
    if not all_ids:
        return {}
    rows_data = TranscriptThinking.for_transcripts(all_ids)
    by_id: dict[int, list[dict[str, object]]] = {}
    for row in rows_data:
        by_id.setdefault(row.transcript_id, []).append({
            "thinking_trace": row.thinking_trace,
            "duration_ms": row.duration_ms,
            "tokens": row.tokens,
        })
    return by_id


def _plan_states(rows: list[dict[str, object]]) -> dict[int, list[dict[str, object]]]:
    opener_ids = [cast("int", r["id"]) for r in rows if r["role"] == "user" and not r["joined"]]
    by_id: dict[int, list[dict[str, object]]] = {}
    for task in PlanTask.for_transcripts(opener_ids):
        by_id.setdefault(task.transcript_id, []).append({
            "number": task.position,
            "title": task.title,
            "task": task.task,
            "status": task.status,
        })
    return by_id


def _rows_to_messages(rows: list[dict[str, object]]) -> list[dict[str, object]]:
    messages: list[dict[str, object]] = []
    conn = Database.conn()
    attachments_by_id = _fetch_attachments_for_transcripts(
        conn, [cast("int", r['id']) for r in rows if r['role'] == 'user']
    )

    turn_scope_ids = Transcript.turn_scope_ids(
        [cast("int", r['id']) for r in rows]
    )
    turn_calls = _fetch_tool_calls_for_transcripts(turn_scope_ids)
    calls_by_transcript = _group_calls_by_transcript(turn_calls)
    delegates = _delegates(turn_calls)

    voice_states = _voice_states(rows)
    thinking_states = _thinking_states(rows)
    plan_states = _plan_states(rows)
    cycle_calls: list[dict[str, object]] = []
    for r in rows:
        msg = _base_message(r)
        own = calls_by_transcript.get(cast("int", r['id']), [])
        chips = _tool_call_chips(own, delegates)
        if chips:
            msg["tool_calls"] = chips
        own_thinking = thinking_states.get(cast("int", r['id']))
        if own_thinking is not None:
            msg["thinking"] = {
                "traces": [t["thinking_trace"] for t in own_thinking],
                "duration_ms": sum(cast("int", t["duration_ms"]) for t in own_thinking),
                "tokens": sum(cast("int", t["tokens"]) for t in own_thinking),
            }
        if r['role'] == 'user':
            cycle_calls = cycle_calls + own if r['joined'] else list(own)
            _apply_user_fields(msg, r, attachments_by_id)
            plan = plan_states.get(cast("int", r['id']))
            if plan is not None:
                msg["plan"] = plan
        else:
            cycle_calls = cycle_calls + own
            _apply_assistant_fields(msg, cycle_calls)
            msg["settled"] = bool(r['settled'])
            msg["voice_state"] = voice_states.get(cast("int", r['id']))
        messages.append(msg)

    return messages


def _bulk_gists(channel: str, turn_ids: list[int]) -> dict[int, str]:
    from controllers.message_processor import MessageProcessor

    mp = MessageProcessor(config_for(_TYPE))
    return mp.gist_service.bulk_get(channel, turn_ids)


def _drop_trailing_cancelled_orphan(
    rows: list[dict[str, object]], latest: TurnExecution | None,
) -> list[dict[str, object]]:
    return rows[:TurnExecution.cancelled_orphan_cutoff(
        [(cast("str", r["role"]), bool(r["joined"])) for r in rows], latest,
    )]


def _page(
    rows: list[dict[str, object]], limit: int | None, before: int | None,
) -> tuple[list[dict[str, object]], bool]:
    if before is not None:
        rows = [r for r in rows if cast("int", r["id"]) < before]
    if limit is None:
        return rows, False
    starts = [i for i, r in enumerate(rows) if i == 0 or (r["role"] == "user" and not r["joined"])]
    if len(starts) <= limit:
        return rows, False
    return rows[starts[-limit]:], True


class TurnSerializerService:

    def serialize(
        self,
        channel: str,
        turn_id: int,
        config_type: str | None = _TYPE,
        limit: int | None = None,
        before: int | None = None,
    ) -> dict[str, object]:
        latest = TurnExecution.latest(channel, turn_id)
        rows = Transcript.by_turn(channel, turn_id)
        rows = _drop_trailing_cancelled_orphan(rows, latest)
        for r in rows:
            if r["tool_call_id"] is not None or r["joined"]:
                r["role"] = "user"
        page, has_more = _page(rows, limit, before)
        messages = _rows_to_messages(page)

        duration_ms = 0
        if len(rows) >= 2:
            span = parse_utc(cast("str", rows[-1]["created_at"])) - parse_utc(cast("str", rows[0]["created_at"]))
            duration_ms = int(span.total_seconds() * 1000)

        state = Thread.feed_states(channel, [turn_id]).get(turn_id)
        return {
            "turn_id": turn_id,
            "gist": _bulk_gists(channel, [turn_id]).get(turn_id),
            "preview": cast("str", rows[0]["content"] or "")[:_PREVIEW_CHARS] if rows else "",
            "last_activity_at": rows[-1]["created_at"] if rows else None,
            "working": TurnExecution.open_turn(channel, turn_id) is not None,
            "duration_ms": duration_ms,
            "messages": messages,
            "has_more": has_more,
            "type": config_type,
            "channel": channel if config_type is None else None,
            "archived": state.archived if state else False,
            "project_id": state.project_id if state else None,
            "unread": state.unread if state else False,
            "context_size": state.context_size if state else None,
            "questions": [] if config_type is None else [
                ask.to_dict() for ask in AskUser.questions_on(Origin(type=config_type, turn_id=turn_id))
            ],
            **_end_state(latest),
        }

    def bulk_gists(self, channel: str, turn_ids: list[int]) -> dict[int, str]:
        return _bulk_gists(channel, turn_ids)

    def tool_call(self, call_id: int) -> dict[str, object] | None:
        call = ToolCall.filter("id", call_id).first()
        if call is None:
            return None
        record: dict[str, object] = {
            "id": call_id,
            "tool_name": call.tool_name,
            "params": json.loads(call.params),
            "result": call.result,
            "summary": call.summary or "",
            "state": call.state,
            "created_at": call.created_at,
            "ended_at": call.ended_at,
        }
        delegate = _delegates([record]).get(call_id)
        record["delegate"] = delegate
        record["pages"] = _pages(call, delegate)
        return record


_default_service: TurnSerializerService | None = None


def get_service() -> TurnSerializerService:
    global _default_service
    if _default_service is None:
        _default_service = TurnSerializerService()
    return _default_service
