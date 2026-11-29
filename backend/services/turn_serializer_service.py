"""Turn serialization service — projects transcript rows into the conversation
message shape used by the thread feed, thread-expand, and thread-batch endpoints.

Owns turn serialisation outright, so the routes stay thin controllers over an
Endpoint/Action contract and the business logic lives in a service class that
non-HTTP callers can reuse without spinning up Flask.

Public API:
* :meth:`serialize` — the single turn-block getter (used by the REST single/
  batch reads and the WS refetch)
* :meth:`bulk_gists` — thread labels for a batch of turn_ids (used by the
  collapsed feed)
* :meth:`tool_call` — one tool call's full record, result included (used by
  the per-call read)
"""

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
from services.database import Database
from services.dispatch_service import DispatchService
from services.file_mapper_service import FileMapperService
from services.locale_service import CHAT_DAY_FMT, CHAT_TIMESTAMP_FMT, format_date
from services.rich_media_parser import parse as _parse_rich_media
from services.time_utils import parse_utc
from configs.channels import config_for
from models.plan_task import PlanTask
from models.tool_call import ToolCall
from models.transcript import Transcript
from models.transcript_thinking import TranscriptThinking
from models.turn_execution import TurnExecution
from models.voice_transcript import VoiceTranscript

logger = logging.getLogger(__name__)

_TYPE = "user"
_PREVIEW_CHARS = 200
_COMPACTOR_TOOL = "chat_history_compactor"


# ── Row → message projection ──────────────────────────────────────────────────


def _fetch_tool_calls_for_transcripts(transcript_ids: list[int]) -> list[dict[str, object]]:
    """Tool-call rows anchored to any of the given transcript ids, ordered by id.

    Rows within the 7-day retention window carry the rich-media payloads the
    parser uses to pair span tags with cards, and the act_summary the frontend
    prints as the blue box under each tool chip. Ordered by ``id`` (not
    ``created_at``, which is 1-second granular and ambiguous within a batch) so
    multiple calls on one row keep their emission order.
    """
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
    """One documents-relative ``relpath`` as the feed renders an attachment:
    its ``filename``, guessed ``mime_type``, ``is_image`` and the
    inline-serving ``/api/files/preview/<relpath>`` URL. The absolute path is
    reconstructed under ``FileMapperService.get_documents_path()``, and
    ``None`` is returned when the file no longer exists on disk — so a
    removed file does not render, matching the soft-delete semantics. Shared
    by the transcript read and the queue read, so one attachment can never
    render two ways."""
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
    """Attachment rows for the given transcript ids, read from ``transcript_files``.

    Each row carries a path relative to ``FileMapperService.get_documents_path()``.
    The absolute path is reconstructed, and the row is silently dropped when the
    file no longer exists on disk — so a removed file does not render, matching
    the prior soft-delete semantics.

    Each attachment carries the inline-serving ``/api/files/preview/<relpath>`` URL.
    """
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
    """Bucket flat tool-call rows by the transcript row that owns each call."""
    by_transcript: dict[int, list[dict[str, object]]] = {}
    for c in calls:
        by_transcript.setdefault(cast("int", c["transcript_id"]), []).append(c)
    return by_transcript


def _base_message(r: dict[str, object]) -> dict[str, object]:
    """The role/content/timestamp/day/created_at shape common to every projected message."""
    return {
        "id": str(cast("int", r['id'])),
        "role": r['role'],
        "content": r['content'] or "",
        "timestamp": format_date(cast("str", r['created_at']), CHAT_TIMESTAMP_FMT, for_ui=True) or "",
        "day": format_date(cast("str", r['created_at']), CHAT_DAY_FMT, for_ui=True) or "",
        # The row's creation instant as ISO-8601 UTC with its offset — the
        # unformatted time a client needs to time ONE exchange (user row → reply
        # row); the block-level duration_ms spans the whole turn, so it cannot.
        # Stored as "YYYY-MM-DD HH:MM:SS", which browsers parse inconsistently.
        "created_at": parse_utc(cast("str", r['created_at'])).isoformat(),
        "turn_id": r['turn_id'],
    }


def _apply_user_fields(msg: dict[str, object], r: dict[str, object], attachments_by_id: dict[int, list[dict[str, object]]]) -> None:
    msg["joined"] = bool(r['joined'])
    attachments = attachments_by_id.get(cast("int", r['id']))
    if attachments:
        msg["attachments"] = attachments
    # A late reply or a subagent's mid-run message carries only which subagent
    # it came from — its tool, the summary of the call that started it, and
    # which of the two it is — and the interface words it; the label the
    # prompt shows ("Reply from subtask #N") is the model's alone.
    # Any other row a tool call caused carries that label ("Task from
    # Chalie"); ordinary input carries neither.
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
    """Chips for whatever transcript row anchors these calls — the user input row
    or an assistant row alike. A model tool call anchors to its own provider
    call's assistant row (empty when that call carried no prose), while the
    turn-zero memory seed, written before any provider call returns, anchors to
    the user row, so chips are role-agnostic (the ratified feed vision: tool
    calls render under WHATEVER row anchors them). Each chip carries the
    ``params`` the call was made with, the persisted ``state`` + ``ended_at``
    so a refetched error stays an error row, not a downgraded neutral chip,
    and ``delegate`` — the child turn the call spawned, from ``delegates`` — so
    a settled row still opens its transcript. Each chip carries its
    tool_calls row ``id``, the id the live frame keys its row on, so the
    client can show a still-running call once. The result stays off the chip:
    :meth:`TurnSerializerService.tool_call` returns it."""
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
        if c["tool_name"] != _COMPACTOR_TOOL
    ]


def _end_state(latest: TurnExecution | None) -> dict[str, bool]:
    """How a turn's most recent execution (*latest*) ended — the one reading
    the turn block and a chip's subagent reference both report.

    ``crashed``: it ended CRASHED — an unhandled step exception, or a process
    death the boot sweep stamped. A crash that produced no reply row is
    otherwise indistinguishable from a normal empty turn on refetch (both
    settle to working:false), so the client needs this to render an "ended
    unexpectedly" note instead of a bare tool-trace footer. ``cancelled``: it
    was stopped — a stopped subagent's transcript otherwise just ends after
    its task, which reads as an empty answer. Both are false while that
    execution is still running. ``stop_reason`` is deliberately NOT exposed:
    it is raw str(exc)/"process death", never user-displayable, so the client
    renders a fixed message."""
    return {
        "crashed": bool(latest and latest.state == TurnExecution.CRASHED),
        "cancelled": bool(latest and latest.state == TurnExecution.CANCELLED),
    }


def _delegates(calls: list[dict[str, object]]) -> dict[int, dict[str, object]]:
    """The child turn each watchable delegate call spawned, keyed by call id:
    one lookup bounded by the calls' lifetimes, and none at all when no call is
    a watchable delegate. Each entry also says whether that turn is still
    ``working`` as of this read and how its most recent execution ended
    (:func:`_end_state`) — on the person's chat a subagent outlives the call
    that started it, so the call's own state cannot say. ``working`` is read
    apart from that execution: a turn can hold a running execution older than
    its most recent one (a message into a turn whose run has a stop requested
    opens a new run instead of joining it)."""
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
    """The page one ``browser`` call reached. A finished call's is the one its
    stored result names; None when the result names no page, or cannot be read
    (logged once per read). A running call has no result yet, so its page is
    the ``url`` it was opened with, when it was given one."""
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
    """The pages a browsing call reached, in order: a ``browser`` call's own
    page; for a ``web_browse`` call, the page of every ``browser`` call its
    child turn (*delegate*) made, a page repeated back to back listed once.
    Empty for every other tool, and for a ``web_browse`` call whose child turn
    is not found."""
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
    """The recorded speech pre-synthesis outcome per settled assistant row, in
    one query. ``ready`` once the audio is stored, ``failed`` once the pipeline
    gave up; a settled row missing from this map has no outcome yet — history
    predating the feature, or a job lost to a restart — and the client's first
    speaker press starts the pipeline through the playback route."""
    settled_ids = [
        cast("int", r["id"]) for r in rows
        if r["role"] == "assistant" and r["settled"]
    ]
    return {
        row.transcript_id: "ready" if row.file_path is not None else "failed"
        for row in VoiceTranscript.for_transcripts(settled_ids)
    }


def _thinking_states(rows: list[dict[str, object]]) -> dict[int, list[dict[str, object]]]:
    """Thinking traces per transcript row, in one batch query.

    Traces anchor to WHATEVER row is the anchor when they are captured — a
    stored provider call's own assistant row, or the user input row for a
    thinking-only empty completion before any call's row exists — so the id
    list includes ALL rows, not just assistant rows. Returns a map from
    transcript_id to a list of trace dicts (traces in row order); rows with no
    thinking rows are absent from the map so the serializer can omit the
    field entirely.
    """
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
    """Batch-load the plan of every message that opens a request (a user row
    that is not joined — a joined message adds to the running plan instead of
    getting its own). Returns a map from transcript_id to its tasks in task
    order (ids rise with position inside one plan); rows with no plan are
    absent so the serializer can omit the field."""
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
    """Project raw transcript rows (oldest-first) into the conversation message
    shape — attachments for user rows, rich-media segments for assistant rows,
    and tool-call chips on WHATEVER row anchors them (user input row included).
    Shared by thread-list and thread-expand."""
    messages: list[dict[str, object]] = []
    conn = Database.conn()
    attachments_by_id = _fetch_attachments_for_transcripts(
        conn, [cast("int", r['id']) for r in rows if r['role'] == 'user']
    )

    # Resolve turn scope from EVERY row, not just assistant rows: the turn-zero
    # memory seed anchors to the user input row, and a turn whose only row so
    # far is that input row has zero assistant rows — keying off assistant ids
    # alone would resolve to an empty scope and silently drop its chips.
    turn_scope_ids = Transcript.turn_scope_ids(
        [cast("int", r['id']) for r in rows]
    )
    # One query for all tool calls across the whole turn scope (chips per row,
    # segments per cycle — see the cycle-scoping note below).
    turn_calls = _fetch_tool_calls_for_transcripts(turn_scope_ids)
    # Group by transcript_id for per-row chip lookup.
    calls_by_transcript = _group_calls_by_transcript(turn_calls)
    delegates = _delegates(turn_calls)

    # Rich-media spans resolve PER ACT CYCLE, not per turn. A turn_id spans the
    # whole thread — many user requests — and each request runs its own ACT loop
    # with its own rich-media ordinal counter that restarts at 1 (DispatchService
    # is constructed per request). So two image_preview calls in the same turn
    # both carry ``image_preview_1``; resolving an assistant row's span against
    # the FLAT turn scope returns the turn's FIRST such call for every card
    # (every image card rendered the first image). Scope each assistant
    # row to its cycle instead: reset at every user row that opens a request
    # (the cycle boundary) — a joined row is read by the request already
    # running, so it continues that cycle — accumulate any assistant-anchored
    # calls, and resolve the span within that window — the one scope where the
    # per-request ordinal is unique.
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
    """Thread labels for a batch of turn_ids, reached through an inert MP's
    ``gist_service`` (cut-over §2.7-style: :meth:`GistService.bulk_get` takes
    ``channel``/``turn_ids`` explicitly and never touches ``mp.config``, so any
    config satisfies construction — zero side-effects, I2)."""
    from controllers.message_processor import MessageProcessor

    mp = MessageProcessor(config_for(_TYPE))
    return mp.gist_service.bulk_get(channel, turn_ids)


def _drop_trailing_cancelled_orphan(
    rows: list[dict[str, object]], latest: TurnExecution | None,
) -> list[dict[str, object]]:
    """Strip a cancelled exchange's trailing, reply-less user rows so it never
    surfaces as a dangling, unanswered bubble on refetch/refresh.

    The rule itself is :meth:`TurnExecution.cancelled_orphan_cutoff` — shared
    with the history ``TranscriptService`` hands the model, so the rendered
    thread and the model's view of it cannot disagree. ``latest`` is fetched
    once by the caller."""
    return rows[:TurnExecution.cancelled_orphan_cutoff(
        [(cast("str", r["role"]), bool(r["joined"])) for r in rows], latest,
    )]


class TurnSerializerService:
    """Turn serialization service — projects transcript rows into the
    conversation message shape used by the thread feed, thread-expand, and
    thread-batch endpoints.

    ``config_type`` is the ConfigType identity string the caller resolved
    ``channel`` from (the same value passed to :func:`config_for`) and is
    stamped onto the returned block as ``type`` — the one piece of state
    a refetching client needs to keep addressing the right channel, since
    ``channel`` alone isn't recoverable from a turn_id (a thread refetched
    without the right ``type`` would otherwise silently resolve to the wrong
    channel and render as an empty block). A delegate turn has no ConfigType:
    it is read by ``channel`` with ``config_type`` None, and the block echoes
    that ``channel`` instead.

    Returns the WHOLE turn (no floor) projected into messages, with every row
    from the turn's SECOND user-role row onward tagged ``thread_message: true``
    — the reply continuation the main spine drops (it renders only the opener)
    and whose mere presence makes the turn a thread (the feed shows the
    opener). The opener is one user row plus every assistant row that follows
    it (each provider call's row — "let me check…" prose, an empty tool-only
    step AND the final settled reply alike) up to (not including) the next
    user row a reply appends — so the boundary keys
    on the second user row's id, the one thing about a reply that is both
    structural (a fresh input row, not a column flip) and immutable once
    written. Neither ``Transcript.settle0`` NOR "first assistant row" work
    here: settle0 names only the terminal row of whichever exchange settled
    first, so an opener that crashed or was cancelled before settling hands it
    to a reply's terminal row and leaves the reply's own rows untagged; and
    "first assistant row" wrongly tags a single-exchange turn's own final reply
    once an earlier provider call's row (a "let me check…" or tool-only step
    row) precedes it. The collapsed-feed metadata (gist, preview, last
    activity) and the
    turn-level render state (``working`` — an open ``turn_executions`` row for
    this (channel, turn_id), i.e. a currently in-flight execution, not merely
    "never settled" — and ``duration_ms``, derived from the row span) are
    folded in."""

    def serialize(self, channel: str, turn_id: int, config_type: str | None = _TYPE) -> dict[str, object]:
        """The single turn-block getter — the REST single/batch reads and the WS
        refetch all flow through here, so one fetch fully determines a turn's render
        with no signal memory.

        ``config_type`` is the ConfigType identity string the caller resolved
        ``channel`` from (the same value passed to :func:`config_for`)
        and is stamped onto the returned block as ``type`` — the one piece of state
        a refetching client needs to keep addressing the right channel, since
        ``channel`` alone isn't recoverable from a turn_id (a thread refetched
        without the right ``type`` would otherwise silently resolve to the wrong
        channel and render as an empty block). A delegate turn has no
        ConfigType: it is read by ``channel`` with ``config_type`` None, and the
        block echoes that ``channel`` instead (``type`` null). Its input row is
        written under the tool's role yet is the turn's input — the task the
        caller handed over — so it renders as a ``user`` message.

        Returns the WHOLE turn (no floor) projected into messages, with every row
        from the turn's SECOND non-joined user-role row onward tagged
        ``thread_message: true``
        — the reply continuation the main spine drops (it renders only the opener)
        and whose mere presence makes the turn a thread (the feed shows the
        opener). The opener is one user row plus every assistant row that follows
        it (each provider call's row — "let me check…" prose, an empty tool-only
        step AND the final settled reply alike), plus any joined user row (a
        message sent into the opener while it was working, read by that same
        exchange), up to (not including) the next user row a reply appends — so
        the boundary keys on the second non-joined user row's id, the one thing
        about a reply that is both structural (a fresh input row, not a column
        flip) and immutable once written. Neither ``Transcript.settle0`` NOR
        "first assistant row" work here: settle0 names only the terminal row of whichever exchange settled
        first, so an opener that crashed or was cancelled before settling hands it
        to a reply's terminal row and leaves the reply's own rows untagged; and
        "first assistant row" wrongly tags a single-exchange turn's own final reply
        once an earlier provider call's row (a "let me check…" or tool-only step
        row) precedes it. The collapsed-feed metadata (gist, preview, last
        activity) and the
        turn-level render state (``working`` — an open ``turn_executions`` row for
        this (channel, turn_id), i.e. a currently in-flight execution, not merely
        "never settled" — and ``duration_ms``, derived from the row span) are
        folded in."""
        latest = TurnExecution.latest(channel, turn_id)
        rows = Transcript.by_turn(channel, turn_id)
        rows = _drop_trailing_cancelled_orphan(rows, latest)
        # A row carries a tool_call_id only when a tool call wrote it: a
        # delegate's input row (the stamp linking it to the call that spawned
        # the turn) or a subtask's reply on its caller's channel. Both are
        # input to their turn, so both read as user rows whatever the role of
        # the config that wrote them. So does a joined row, a message sent into
        # the turn while it works, plan nudges included.
        for r in rows:
            if r["tool_call_id"] is not None or r["joined"]:
                r["role"] = "user"
        messages = _rows_to_messages(rows)

        user_ids = [cast("int", r["id"]) for r in rows if r["role"] == "user" and not r["joined"]]
        boundary = user_ids[1] if len(user_ids) > 1 else None
        for m in messages:
            if boundary is not None and int(cast("str", m["id"])) >= boundary:
                m["thread_message"] = True

        duration_ms = 0
        if len(rows) >= 2:
            span = parse_utc(cast("str", rows[-1]["created_at"])) - parse_utc(cast("str", rows[0]["created_at"]))
            duration_ms = int(span.total_seconds() * 1000)

        return {
            "turn_id": turn_id,
            "gist": _bulk_gists(channel, [turn_id]).get(turn_id),
            "preview": cast("str", rows[0]["content"] or "")[:_PREVIEW_CHARS] if rows else "",
            "last_activity_at": rows[-1]["created_at"] if rows else None,
            "working": TurnExecution.open_turn(channel, turn_id) is not None,
            "duration_ms": duration_ms,
            "messages": messages,
            "type": config_type,
            "channel": channel if config_type is None else None,
            **_end_state(latest),
        }

    def bulk_gists(self, channel: str, turn_ids: list[int]) -> dict[int, str]:
        return _bulk_gists(channel, turn_ids)

    def tool_call(self, call_id: int) -> dict[str, object] | None:
        """One tool call's full record — the per-call read behind an opened row. Holds
        what the chip holds plus ``created_at``, the stored ``result`` text
        (``""`` while the call is still running) and the ``pages`` a browsing
        call reached. None when no row has this id."""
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


# Module-level singleton, mirroring the pattern in other services.
_default_service: TurnSerializerService | None = None


def get_service() -> TurnSerializerService:
    """Return the module-level singleton."""
    global _default_service
    if _default_service is None:
        _default_service = TurnSerializerService()
    return _default_service
