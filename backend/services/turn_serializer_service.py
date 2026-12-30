
from __future__ import annotations

import json
import logging
import mimetypes
import os
import urllib.parse
from collections.abc import Sequence
from typing import cast

from abilities._registry import AbilityRegistry
from abilities.browser import BrowserAbility
from abilities.browser_agent import BrowserAgentAbility
from abilities.goal_critic import GoalCriticAbility
from abilities.subtask_agent import reply_from, speaker
from services.agent_service import AgentService
from services.ask_user import AskUser, Origin
from services.attachment_store import AttachmentStore
from services.dispatch_service import DispatchService
from services.file_mapper_service import FileMapperService
from services.locale_service import CHAT_TIMESTAMP_FMT, format_date
from services.markup import markdown_to_html, sanitize
from services.rich_media_parser import latest_per_object, rich_segment
from services.rich_media_parser import card as _rich_card
from services.rich_media_parser import enrich_payload
from services.rich_media_parser import parse as _parse_rich_media
from services.rich_media_parser import tags as _rich_tags
from services.time_utils import parse_utc
from services.turn_compaction_service import COMPACTIONS
from models.plan_task import PlanTask
from models.thread import Thread
from models.tool_call import ToolCall
from models.transcript import Transcript
from models.transcript_file import TranscriptFile
from models.transcript_thinking import ThinkingSummary, TranscriptThinking
from models.turn_execution import TurnExecution
from models.voice_transcript import VoiceTranscript

logger = logging.getLogger(__name__)

_TYPE = "user"
_PREVIEW_CHARS = 200


def _fetch_tool_calls_for_transcripts(
    rows: list[dict[str, object]], fields: Sequence[str],
) -> list[dict[str, object]]:
    if not rows:
        return []
    return [
        {**call, "params": json.loads(cast("str", call["params"]))}
        for call in ToolCall.chips([cast("int", r["id"]) for r in rows], fields)
    ]


def attachment_of(relpath: str) -> dict[str, object] | None:
    held = AttachmentStore.is_held(relpath)
    try:
        path = str(FileMapperService.get_data_path(relpath)) if held else AttachmentStore.locate(relpath)[0]
    except ValueError:
        logger.warning("[TurnSerializer] attachment link does not resolve: %s", relpath)
        return None
    if not os.path.exists(path):
        return None
    name = AttachmentStore.display_name(relpath)
    mime = mimetypes.guess_type(name)[0] or ""
    return {
        "filename": name,
        "mime_type": mime,
        "is_image": mime.startswith("image/"),
        "url": "" if held else f"/api/files/preview/{urllib.parse.quote(relpath)}",
    }


def _fetch_attachments_for_transcripts(transcript_ids: list[int]) -> dict[int, list[dict[str, object]]]:
    by_id: dict[int, list[dict[str, object]]] = {}
    for tid, links in TranscriptFile.links_by_transcript(transcript_ids).items():
        for relpath in links:
            attachment = attachment_of(relpath)
            if attachment is not None:
                by_id.setdefault(tid, []).append(attachment)
    return by_id


def _group_calls_by_transcript(calls: list[dict[str, object]]) -> dict[int, list[dict[str, object]]]:
    by_transcript: dict[int, list[dict[str, object]]] = {}
    for c in calls:
        by_transcript.setdefault(cast("int", c["transcript_id"]), []).append(c)
    return by_transcript


def _base_message(r: dict[str, object], user_id: int) -> dict[str, object]:
    return {
        "id": str(cast("int", r['id'])),
        "role": r['role'],
        "content": r['content'] or "",
        "timestamp": format_date(cast("str", r['created_at']), user_id, CHAT_TIMESTAMP_FMT) or "",
        "created_at": parse_utc(cast("str", r['created_at'])).isoformat(),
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
        channel, thread_id = cast("str", entry["channel"]), cast("int", entry["thread_id"])
        entry["working"] = TurnExecution.open_turn(channel, thread_id) is not None
        entry.update(_end_state(TurnExecution.latest(channel, thread_id)))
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
    if call.tool_name != BrowserAgentAbility.NAME or delegate is None:
        return []
    pages: list[dict[str, str]] = []
    for child in ToolCall.by_turn(cast("str", delegate["channel"]), cast("int", delegate["thread_id"])):
        if child.tool_name != BrowserAbility.NAME:
            continue
        page = _browser_page(child)
        if page and (not pages or pages[-1]["url"] != page["url"]):
            pages.append(page)
    return pages


def _critic_reply(call: ToolCall) -> str | None:
    if call.tool_name != GoalCriticAbility.NAME:
        return None
    call_id = cast("int", call.id)
    delegate = Transcript.delegate_turns(
        {call_id: (call.created_at, call.ended_at)},
    ).get(call_id)
    if delegate is None:
        return None
    answer_id = Transcript.last_answer_id(
        cast("str", delegate["channel"]), cast("int", delegate["thread_id"]),
    )
    if answer_id is None:
        return None
    row = Transcript.get(answer_id)
    if row is None:
        return None
    content = row.content.strip()
    if not content:
        return None
    return sanitize(markdown_to_html(content))


def _card_segments(
    calls: list[dict[str, object]], user_id: int, placed: set[int],
) -> list[dict[str, object]]:
    return [
        rich_segment(
            cast("str", c["tool_name"]), cast("int", c["id"]), cast("str", c["created_at"]), None, user_id,
        )
        for c in latest_per_object(calls, placed)
    ]


def _placed_call_ids(messages: list[dict[str, object]]) -> set[int]:
    return {
        cast("int", seg["tool_call_id"])
        for msg in messages
        for seg in cast("list[dict[str, object]]", msg.get("segments", []))
        if seg["type"] == "rich"
    }


def _apply_assistant_fields(msg: dict[str, object], cycle_ids: list[int], user_id: int) -> None:
    content = str(msg["content"] or "")
    tags = _rich_tags(content)
    segments = _parse_rich_media(
        content, ToolCall.rich_calls(cycle_ids, tags) if tags else {}, user_id,
    )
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


def _rows_to_messages(rows: list[dict[str, object]], fields: Sequence[str], user_id: int) -> list[dict[str, object]]:
    messages: list[dict[str, object]] = []
    attachments_by_id = _fetch_attachments_for_transcripts(
        [cast("int", r['id']) for r in rows if r['role'] == 'user']
    )

    turn_calls = _fetch_tool_calls_for_transcripts(rows, fields)
    calls_by_transcript = _group_calls_by_transcript(turn_calls)
    delegates = _delegates(turn_calls)

    voice_states = _voice_states(rows)
    thinking_states = TranscriptThinking.summaries([cast("int", r["id"]) for r in rows])
    plan_states = _plan_states(rows)
    cycle_ids: list[int] = []
    card_calls: list[dict[str, object]] = []
    closing: dict[str, object] | None = None
    for r in rows:
        msg = _base_message(r, user_id)
        own = calls_by_transcript.get(cast("int", r['id']), [])
        _apply_activity(msg, _tool_call_chips(own, delegates), thinking_states.get(cast("int", r['id'])))
        card_calls.extend(c for c in own if c["card"] is not None)
        if r['role'] == 'user':
            cycle_ids = [*cycle_ids, cast("int", r['id'])] if r['joined'] else [cast("int", r['id'])]
            _apply_user_fields(msg, r, attachments_by_id)
            plan = plan_states.get(cast("int", r['id']))
            if plan is not None:
                msg["plan"] = plan
        else:
            cycle_ids = [*cycle_ids, cast("int", r['id'])]
            _apply_assistant_fields(msg, cycle_ids, user_id)
            if r['settled']:
                closing = msg
            msg["settled"] = bool(r['settled'])
            msg["voice_state"] = voice_states.get(cast("int", r['id']))
        messages.append(msg)

    _lead_with_cards(closing, card_calls, user_id, _placed_call_ids(messages))
    return messages


def _apply_activity(
    msg: dict[str, object], chips: list[dict[str, object]], thinking: ThinkingSummary | None,
) -> None:
    if chips:
        msg["tool_calls"] = chips
    if thinking is not None:
        msg["thinking"] = {
            "count": thinking.trace_count,
            "duration_ms": thinking.duration_ms,
            "tokens": thinking.tokens,
        }


def _lead_with_cards(
    closing: dict[str, object] | None, card_calls: list[dict[str, object]], user_id: int, placed: set[int],
) -> None:
    if closing is None:
        return
    segments = cast("list[dict[str, object]]", closing["segments"])
    closing["segments"] = [*_card_segments(card_calls, user_id, placed), *segments]


def _bulk_gists(channel: str, turn_ids: list[int]) -> dict[int, str]:
    return Thread.summaries(channel, turn_ids)


def _relabel_roles(rows: list[dict[str, object]]) -> list[dict[str, object]]:
    for r in rows:
        if r["tool_call_id"] is not None or r["joined"]:
            r["role"] = "user"
    return rows


def _drop_trailing_cancelled_orphans(
    turns: list[int], latest: TurnExecution | None,
) -> list[int]:
    kept = list(turns)
    while kept and TurnExecution.drops_orphans(latest):
        rows = _relabel_roles(Transcript.turn_rows(kept[-1]))
        if TurnExecution.cancelled_orphan_cutoff([(cast("str", r["role"]), bool(r["joined"])) for r in rows], latest):
            break
        kept.pop()
    return kept


def _duration_ms(span: tuple[str, str, str, int]) -> int:
    return int((parse_utc(span[2]) - parse_utc(span[1])).total_seconds() * 1000)


class TurnSerializerService:

    def serialize(
        self,
        channel: str,
        turn_id: int,
        config_type: str | None = _TYPE,
        limit: int | None = None,
        before: int | None = None,
        *,
        user_id: int,
    ) -> dict[str, object]:
        latest = TurnExecution.latest(channel, turn_id)
        turns, has_more = Transcript.turn_starts(channel, turn_id, limit, before)
        kept = turns if before is not None else _drop_trailing_cancelled_orphans(turns, latest)
        dropped = turns[len(kept)] if len(kept) < len(turns) else None
        span = None if turns and not kept else Transcript.thread_span(channel, turn_id, dropped)

        state = Thread.feed_states(channel, [turn_id], user_id).get(turn_id)
        agent = AgentService.of_channel(channel)
        return {
            "thread_id": turn_id,
            "gist": _bulk_gists(channel, [turn_id]).get(turn_id),
            "preview": span[0][:_PREVIEW_CHARS] if span else "",
            "last_activity_at": span[2] if span else None,
            "last_row_id": span[3] if span else 0,
            "working": TurnExecution.open_turn(channel, turn_id) is not None,
            "duration_ms": _duration_ms(span) if span else 0,
            "turns": kept,
            "has_more": has_more,
            "type": config_type,
            "channel": channel if config_type is None else None,
            "archived": state.archived if state else False,
            "project_id": state.project_id if state else None,
            "unread": state.unread if state else False,
            "context_size": state.context_size if state else None,
            "model": agent.model if agent else None,
            "questions": [] if config_type is None else [
                ask.to_dict() for ask in AskUser.questions_on(Origin(type=config_type, thread_id=turn_id))
            ],
            **_end_state(latest),
        }

    def turn(self, turn_id: int, fields: Sequence[str], user_id: int) -> dict[str, object] | None:
        rows = Transcript.turn_rows(turn_id)
        if not rows:
            return None
        return {
            "turn_id": turn_id,
            "thread_id": cast("int", rows[0]["turn_id"]),
            "messages": _rows_to_messages(_relabel_roles(rows), fields, user_id),
        }

    def bulk_gists(self, channel: str, turn_ids: list[int]) -> dict[int, str]:
        return _bulk_gists(channel, turn_ids)

    def tool_call(self, call_id: int, *, user_id: int) -> dict[str, object] | None:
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
        if call.card is not None:
            record["card"] = enrich_payload(call.tool_name, cast("object", json.loads(call.card)), user_id)
        else:
            record["card"] = _rich_card(call.tool_name, call.result, user_id)
        record["critic_reply"] = _critic_reply(call)
        return record

    def thinking(self, transcript_id: int) -> list[str] | None:
        rows = TranscriptThinking.for_transcripts([transcript_id])
        if not rows:
            return None
        return [row.thinking_trace for row in rows]


_default_service: TurnSerializerService | None = None


def get_service() -> TurnSerializerService:
    global _default_service
    if _default_service is None:
        _default_service = TurnSerializerService()
    return _default_service
