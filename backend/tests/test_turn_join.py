"""Feature tests: a message sent into a lane that is busy WAITS; it never joins.

A lane is (channel, thread): ``POST /api/threads/-1`` sends into the main lane
(a new thread), ``POST /api/threads/<id>`` into that thread's own lane (a
reply). A lane with a turn working keeps a new message in the message queue;
when the turn ends — completed or stopped — the oldest waiting message opens a
turn of its own on the lane. A lane with nothing working opens the message at
once. These tests drive the real send endpoint, the real ``MessageProcessor``
(deliver and drain), the real transcript / turn-execution / message-queue
tables, the queue read endpoint and the real turn serializer and act trail,
against the real migrated SQLite database.

The module's helpers (the provider double, ``_post``, ``_opened``, ``_rows``…)
are shared by the other turn feature tests, and the tests of how joined rows —
the plan nudge's own rows — render are kept in sections 6 and 7.

The only substitution is the LLM network boundary
(``services.provider_service.build_client``, the seam every turn-driving test
uses): a scripted double that can hold one call open so a message can be sent
while the provider is "thinking". One test also holds a tool call open the same
way, wrapping the real dispatcher so the real tool still runs.

Assertions are on observable state — HTTP results, the queue read, transcript
rows, execution rows, the settled flag, the model-facing request bodies — never
on how many times the provider was called: a completed user turn spawns
best-effort post-turn calls of its own on shared daemon threads, so that count
is not the turn's.
"""

import io
import sqlite3
import threading
import time
from collections.abc import Iterator
from pathlib import Path
from typing import cast

import pytest
from flask.testing import FlaskClient
from werkzeug.test import TestResponse

import services.provider_service as provider_service
from configs.channels.user import UserConfig
from controllers.message_processor import MessageProcessor
from models.provider_response import ProviderResponse
from models.thread import Thread
from models.tool_call import ToolCall
from models.transcript import Transcript
from services.dispatch_service import DispatchService
from services.file_mapper_service import FileMapperService
from services.prompt_service import PromptService
from services.provider_api import ProviderApiRequest
from services.turn_serializer_service import get_service as _serializer
from tests.test_act_trail_exchange_scope import _assistant_row, _bare_mp, _input_row, _tool_call
from tests.helpers import NO_PLAN, is_planning_request

pytestmark = pytest.mark.unit

_CHANNEL = "user"
_DRAIN_NAMES = ("skill-suggest", "thread-gist")
_DRAIN_PREFIXES = ("turn-", "memory-step-")

AuthedClient = tuple[FlaskClient, sqlite3.Connection, object]


# ── the provider double and the harness around it ────────────────────────────


class _Provider:
    """Replays scripted responses in order and records each request body.

    Past the script it answers with a benign terminal reply (the best-effort
    post-turn calls a finished turn spawns are not scripted for). ``hold_next``
    makes the next ``send`` park until ``release`` is set, signalling ``entered``
    first — the window in which a test sends a message into the working turn.
    ``abort`` ends a parked call the way a real client's abort ends its request:
    the call raises instead of answering."""

    _TERMINAL = ProviderResponse(text="done", model="scripted-terminal", tool_calls=None)

    def __init__(self) -> None:
        self._queue: list[ProviderResponse] = []
        self._lock = threading.Lock()
        self._holding = False
        self.bodies: list[str] = []
        self.entered = threading.Event()
        self.release = threading.Event()
        self.aborted = threading.Event()

    def script(self, *responses: ProviderResponse) -> None:
        with self._lock:
            self._queue.extend(responses)

    def hold_next(self) -> None:
        self.entered.clear()
        self.release.clear()
        with self._lock:
            self._holding = True

    def get_context_limit(self) -> int:
        return 200000

    def abort(self) -> None:
        self.aborted.set()
        self.release.set()

    def send(self, dto: ProviderApiRequest) -> ProviderResponse:
        if is_planning_request(dto):
            return NO_PLAN
        with self._lock:
            self.bodies.append(str(dto.messages[0]["content"]))
            response = self._queue.pop(0) if self._queue else self._TERMINAL
            hold, self._holding = self._holding, False
        if hold:
            self.entered.set()
            assert self.release.wait(10), "the held provider call was never released"
            if self.aborted.is_set():
                raise ConnectionAbortedError("the provider call was aborted")
        return response


def _drain(timeout_s: float = 10.0) -> None:
    """Join every daemon a turn spawns — the drive thread, the post-turn
    suggestion, the thread label and the memory step — so the turn has fully
    settled and nothing leaks into the next test."""
    deadline = time.monotonic() + timeout_s
    while time.monotonic() < deadline:
        pending = [
            t for t in threading.enumerate()
            if t.name in _DRAIN_NAMES or t.name.startswith(_DRAIN_PREFIXES)
        ]
        if not pending:
            return
        for t in pending:
            t.join(timeout=max(0.0, deadline - time.monotonic()))
    leftover = [t.name for t in threading.enumerate() if t.name in _DRAIN_NAMES or t.name.startswith(_DRAIN_PREFIXES)]
    assert not leftover, f"background turn threads never finished: {leftover}"


@pytest.fixture
def provider(chat_provider: sqlite3.Connection, monkeypatch: pytest.MonkeyPatch) -> Iterator[_Provider]:
    double = _Provider()
    monkeypatch.setattr(provider_service, "build_client", lambda *_a, **_k: double)
    yield double
    double.release.set()  # a failed test must not strand a parked drive thread
    _drain()


def _say(text: str) -> ProviderResponse:
    return ProviderResponse(text=text, model="scripted", tool_calls=None)


def _post(client: FlaskClient, turn_id: int, text: str, **form: str) -> TestResponse:
    return client.post(f"/api/threads/{turn_id}", data={"text": text, **form})


def _result(resp: TestResponse) -> dict[str, object]:
    assert resp.status_code == 200, resp.get_data(as_text=True)
    return cast("dict[str, object]", cast("dict[str, object]", resp.get_json())["result"])


def _opened(resp: TestResponse) -> dict[str, object]:
    """The execution row of the turn a send opened at once — the send's lane
    was free, so the message was not left waiting in the queue."""
    result = _result(resp)
    assert result["queued"] is False, result
    return cast("dict[str, object]", result["execution"])


def _rows(turn_id: int) -> list[tuple[object, object, object, object]]:
    """The turn's transcript as ``(role, content, settled, joined)``, in order."""
    return [
        (r["role"], r["content"], r["settled"], r["joined"])
        for r in Transcript.by_turn(_CHANNEL, turn_id)
    ]


def _answers(turn_id: int) -> list[tuple[object, object]]:
    """The turn's assistant rows as ``(content, settled)``, in order."""
    return [(content, settled) for role, content, settled, _ in _rows(turn_id) if role == "assistant"]


def _executions(db: sqlite3.Connection, turn_id: int) -> list[tuple[int, str]]:
    cur = db.execute(
        "SELECT id, state FROM turn_executions WHERE channel = ? AND turn_id = ? ORDER BY id",
        (_CHANNEL, turn_id),
    )
    return [(int(r["id"]), str(r["state"])) for r in cur.fetchall()]


def _label_thread(turn_id: int) -> None:
    """Give a thread its label up front. A reply into an unlabelled thread
    launches a label-writing call of its own at the same provider, which would
    race the reply's own call for the scripted responses."""
    assert Thread.set_summary(_CHANNEL, turn_id, "seeded label")


def _start_working_turn(client: FlaskClient, provider: _Provider, text: str) -> dict[str, object]:
    """Send a new thread and wait until its first provider call is in flight."""
    provider.hold_next()
    opened = _opened(_post(client, -1, text))
    assert provider.entered.wait(10), "the turn never reached its provider call"
    return opened


def _finished_thread(client: FlaskClient, provider: _Provider, text: str, answer: str) -> dict[str, object]:
    """Send a new thread and run it to completion, labelled, so a later reply
    into it is the only caller of the provider."""
    provider.script(_say(answer))
    opened = _opened(_post(client, -1, text))
    _drain()
    _label_thread(cast("int", opened["turn_id"]))
    return opened


def _queue(client: FlaskClient) -> list[dict[str, object]]:
    """The messages the queue read returns, oldest first."""
    resp = client.get("/api/threads/queue", query_string={"type": "user"})
    assert resp.status_code == 200, resp.get_data(as_text=True)
    return cast("list[dict[str, object]]", _result(resp)["messages"])


def _queued_texts(client: FlaskClient) -> list[tuple[object, object]]:
    """The waiting messages as ``(lane, text)``, oldest first."""
    return [(m["thread_id"], m["message"]) for m in _queue(client)]


def _texts(turn_id: int) -> list[object]:
    """The turn's user rows' text, in order."""
    return [content for role, content, _, _ in _rows(turn_id) if role == "user"]


# ── 1. a busy lane queues, a finished turn opens the next ────────────────────


def test_a_reply_into_a_working_thread_waits_then_opens_its_own_turn(
    authed_client: AuthedClient, provider: _Provider,
) -> None:
    """While the first question is still being answered, a message is sent
    into the thread. It does not join: it comes back queued with no execution,
    nothing is written to the transcript, no second execution opens, and the
    queue read shows it on the thread's lane. When the turn ends, it opens a
    fresh execution on the same thread as a real input row, and the queue is
    empty."""
    client, db, _store = authed_client
    provider.script(_say("First answer."))
    opened = _start_working_turn(client, provider, "question")
    turn_id = cast("int", opened["turn_id"])
    _label_thread(turn_id)

    waiting = _result(_post(client, turn_id, "one more thing"))

    assert waiting["queued"] is True
    assert waiting["thread_id"] == turn_id
    assert waiting["execution"] is None
    assert _executions(db, turn_id) == [(cast("int", opened["id"]), "working")]
    assert _rows(turn_id) == [("user", "question", 0, 0)]
    [message] = _queue(client)
    assert (message["thread_id"], message["role"], message["message"], message["attachments"]) == (
        turn_id, "user", "one more thing", [],
    )

    provider.release.set()
    _drain()

    assert [state for _, state in _executions(db, turn_id)] == ["completed", "completed"]
    assert _executions(db, turn_id)[0][0] == opened["id"]
    assert _texts(turn_id) == ["question", "one more thing"]
    assert ("user", "one more thing", 0, 0) in _rows(turn_id)
    assert [settled for _, settled in _answers(turn_id)] == [1, 1]
    assert _answers(turn_id)[0] == ("First answer.", 1)
    assert "one more thing" not in provider.bodies[0]
    assert any("one more thing" in body for body in provider.bodies[1:])
    assert _queue(client) == []


def test_queued_sends_merge_and_an_identical_repeat_is_ignored(
    authed_client: AuthedClient, provider: _Provider,
) -> None:
    """A second send into a lane that already has a message waiting is
    appended to it, ``\n\n`` between — one waiting message, not two. Sending
    again what already waits changes nothing. The merged text is what opens
    the turn: one input row holding both messages."""
    client, db, _store = authed_client
    provider.script(_say("First answer."))
    opened = _start_working_turn(client, provider, "question")
    turn_id = cast("int", opened["turn_id"])
    _label_thread(turn_id)

    first = _result(_post(client, turn_id, "alpha"))
    second = _result(_post(client, turn_id, "beta"))
    assert first["queued"] is second["queued"] is True
    assert _queued_texts(client) == [(turn_id, "alpha\n\nbeta")]

    for repeat in ("beta", "alpha\n\nbeta"):
        assert _result(_post(client, turn_id, repeat))["queued"] is True
        assert _queued_texts(client) == [(turn_id, "alpha\n\nbeta")]
    assert _texts(turn_id) == ["question"]

    provider.release.set()
    _drain()

    assert _texts(turn_id) == ["question", "alpha\n\nbeta"]
    assert [state for _, state in _executions(db, turn_id)] == ["completed", "completed"]
    assert _queue(client) == []


def test_a_reply_into_a_finished_thread_opens_at_once_and_the_join_field_is_not_read(
    authed_client: AuthedClient, provider: _Provider,
) -> None:
    """Once a turn has ended its lane is free: a reply into it opens at once —
    queued False, a new execution on the same thread, its row a real input row.
    The old ``join`` form field means nothing now: sent with it, a message into
    the finished thread is still a reply on that thread, never a new thread."""
    client, db, _store = authed_client
    opener = _finished_thread(client, provider, "question", "A1")
    turn_id = cast("int", opener["turn_id"])

    provider.script(_say("Reply answer."))
    reply = _opened(_post(client, turn_id, "follow up"))
    _drain()

    assert reply["turn_id"] == turn_id
    assert reply["id"] != opener["id"]
    assert ("user", "follow up", 0, 0) in _rows(turn_id)
    assert _queue(client) == []

    provider.script(_say("Another answer."))
    flagged = _result(_post(client, turn_id, "with the old flag", join="1"))
    _drain()

    assert flagged["queued"] is False
    assert flagged["thread_id"] == turn_id
    assert ("user", "with the old flag", 0, 0) in _rows(turn_id)
    assert [state for _, state in _executions(db, turn_id)] == ["completed"] * 3


# ── 2. lanes are independent ─────────────────────────────────────────────────


def test_a_new_thread_opens_at_once_while_only_a_reply_is_running(
    authed_client: AuthedClient, provider: _Provider,
) -> None:
    """The main lane is held by a thread's opening exchange only. While just a
    later reply into a finished thread runs, a new thread is not queued behind
    it: it opens its own thread and execution, and the running reply is left
    exactly as it was."""
    client, db, _store = authed_client
    opener = _finished_thread(client, provider, "question", "A1")
    turn_id = cast("int", opener["turn_id"])

    provider.hold_next()
    reply = _opened(_post(client, turn_id, "reply into the thread"))
    assert provider.entered.wait(10)

    side = _opened(_post(client, -1, "side question"))

    assert side["turn_id"] != turn_id
    assert [state for _, state in _executions(db, turn_id)] == ["completed", "working"]
    assert _executions(db, turn_id)[-1][0] == reply["id"]
    assert _queue(client) == []
    provider.release.set()
    _drain()
    assert ("user", "side question", 0, 0) in _rows(cast("int", side["turn_id"]))


def test_a_reply_opens_at_once_while_only_another_threads_opening_exchange_runs(
    authed_client: AuthedClient, provider: _Provider,
) -> None:
    """A reply's lane is its own thread. While a different thread's opening
    exchange is working, a reply into a finished thread is not queued: it
    opens a new execution on that thread and the working one is left alone."""
    client, db, _store = authed_client
    finished = cast("int", _finished_thread(client, provider, "first question", "A1")["turn_id"])
    working = _start_working_turn(client, provider, "second question")

    reply = _opened(_post(client, finished, "reply into the first"))

    assert reply["turn_id"] == finished
    assert _executions(db, cast("int", working["turn_id"])) == [(cast("int", working["id"]), "working")]
    assert _queue(client) == []
    provider.release.set()
    _drain()
    assert [state for _, state in _executions(db, finished)] == ["completed", "completed"]
    assert ("user", "reply into the first", 0, 0) in _rows(finished)


def test_a_new_thread_sent_while_another_threads_opening_runs_waits_then_opens_its_own_thread(
    authed_client: AuthedClient, provider: _Provider,
) -> None:
    """The main lane is busy while a thread's opening exchange runs. A new
    thread sent then waits on lane 0 — nothing is written for it — and when
    the opening exchange ends it opens a thread of its own, not a reply into
    the first."""
    client, db, _store = authed_client
    provider.script(_say("First answer."))
    opened = _start_working_turn(client, provider, "first question")
    first = cast("int", opened["turn_id"])

    waiting = _result(_post(client, -1, "second question"))

    assert waiting["queued"] is True
    assert waiting["thread_id"] == 0
    assert waiting["execution"] is None
    assert _queued_texts(client) == [(0, "second question")]
    assert db.execute(
        "SELECT COUNT(*) FROM transcript WHERE channel = ? AND content = ?", (_CHANNEL, "second question"),
    ).fetchone()[0] == 0

    provider.release.set()
    _drain()

    rows = db.execute(
        "SELECT DISTINCT turn_id FROM transcript WHERE channel = ? AND role = 'user' AND content = ?",
        (_CHANNEL, "second question"),
    ).fetchall()
    assert len(rows) == 1
    second = cast("int", rows[0]["turn_id"])
    assert second != first
    assert _texts(first) == ["first question"]
    assert [state for _, state in _executions(db, first)] == ["completed"]
    assert [state for _, state in _executions(db, second)] == ["completed"]
    assert _queue(client) == []


# ── 3. stopping ──────────────────────────────────────────────────────────────


def test_stopping_a_turn_ends_it_cancelled_and_opens_the_message_waiting_behind_it(
    authed_client: AuthedClient, provider: _Provider,
) -> None:
    """The user sends an addition, then hits stop before the model answers. The
    stop ends the call still in flight — nothing else releases it — and the
    turn ends cancelled (not crashed) and stores no answer. The waiting
    addition is not lost and not joined: it leaves the queue and opens a fresh
    turn on the thread, and refetching the thread shows the question and the
    addition as two ordinary messages."""
    client, db, _store = authed_client
    provider.script(_say("never stored"))
    opened = _start_working_turn(client, provider, "long job")
    turn_id = cast("int", opened["turn_id"])
    _label_thread(turn_id)
    assert _result(_post(client, turn_id, "stranded"))["queued"] is True

    stop = cast("dict[str, object]", client.delete(f"/api/threads/{turn_id}").get_json())
    assert cast("dict[str, object]", stop["result"])["cancelled"] is True
    _drain()

    assert provider.aborted.is_set()
    executions = _executions(db, turn_id)
    assert executions[0] == (cast("int", opened["id"]), "cancelled")
    assert [state for _, state in executions] == ["cancelled", "completed"]
    assert _texts(turn_id) == ["long job", "stranded"]
    assert ("user", "stranded", 0, 0) in _rows(turn_id)
    assert _queue(client) == []
    block = cast("dict[str, object]", client.get(f"/api/threads/{turn_id}").get_json())
    messages = cast("list[dict[str, object]]", cast("dict[str, object]", block["result"])["messages"])
    assert [m["content"] for m in messages if m["role"] == "user"] == ["long job", "stranded"]
    assert [m["joined"] for m in messages if m["role"] == "user"] == [False, False]


# ── 4. a message sent during a tool call ─────────────────────────────────────


def test_a_message_sent_while_a_tool_runs_is_never_read_by_that_turn(
    authed_client: AuthedClient, provider: _Provider, monkeypatch: pytest.MonkeyPatch,
) -> None:
    """The model calls a tool, and the user sends a message while that tool is
    still running. The message waits: the request after the tool returns shows
    the tool's line and not the message, the turn settles on its own answer,
    and only then does the message open a turn of its own and reach the
    model."""
    client, db, _store = authed_client
    tool_entered, tool_release = threading.Event(), threading.Event()
    real_dispatch = DispatchService.dispatch

    def held_dispatch(self: DispatchService, tool_name: str, params: dict[str, object]) -> str:
        if tool_name == "noop_probe":
            tool_entered.set()
            assert tool_release.wait(10), "the held tool was never released"
        return real_dispatch(self, tool_name, params)

    monkeypatch.setattr(DispatchService, "dispatch", held_dispatch)
    provider.script(
        ProviderResponse(text="Looking.", model="scripted", tool_calls=[{"name": "noop_probe", "input": {"q": 1}}]),
        _say("Done, and noted."),
    )
    try:
        opened = _opened(_post(client, -1, "check it"))
        turn_id = cast("int", opened["turn_id"])
        assert tool_entered.wait(10), "the turn never reached its tool call"
        waiting = _result(_post(client, turn_id, "also check Y"))
        assert waiting["queued"] is True
        assert _texts(turn_id) == ["check it"]
    finally:
        tool_release.set()
    _drain()

    assert "noop_probe" in provider.bodies[1]
    assert "also check Y" not in provider.bodies[1]
    assert _answers(turn_id)[:2] == [("Looking.", 0), ("Done, and noted.", 1)]
    assert _texts(turn_id) == ["check it", "also check Y"]
    assert any("also check Y" in body for body in provider.bodies[2:])
    assert [state for _, state in _executions(db, turn_id)] == ["completed", "completed"]
    assert _queue(client) == []


# ── 5. files ─────────────────────────────────────────────────────────────────


def test_a_file_sent_to_a_busy_thread_waits_and_is_linked_only_when_its_turn_opens(
    authed_client: AuthedClient, provider: _Provider, tmp_path: Path, monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A file sent with a message into a thread that is still working is not
    refused: it waits with the message, shown on the queue read as an
    attachment. No transcript row and no ``transcript_files`` link exist until
    the message's turn opens; then the row and its link land together. Sent
    into the same thread once it is free, a file is linked to the reply the
    moment it opens."""
    client, db, _store = authed_client
    monkeypatch.setattr(FileMapperService, "_DOCUMENTS_DIR", tmp_path / "documents")
    monkeypatch.setattr(FileMapperService, "get_file_index_db_path", lambda *_: tmp_path / "file_index.sqlite")

    def send_file(turn_id: int) -> TestResponse:
        return client.post(
            f"/api/threads/{turn_id}",
            data={"text": "see attached", "files": (io.BytesIO(b"quarterly numbers"), "note.txt")},
        )

    def links() -> int:
        return int(db.execute("SELECT COUNT(*) FROM transcript_files").fetchone()[0])

    provider.script(_say("First answer."))
    opened = _start_working_turn(client, provider, "question")
    turn_id = cast("int", opened["turn_id"])
    _label_thread(turn_id)

    waiting = send_file(turn_id)

    assert waiting.status_code == 200
    result = cast("dict[str, object]", cast("dict[str, object]", waiting.get_json())["result"])
    assert (result["queued"], result["execution"]) == (True, None)
    [message] = _queue(client)
    assert message["message"] == "see attached"
    assert len(cast("list[object]", message["attachments"])) == 1
    assert _rows(turn_id) == [("user", "question", 0, 0)]
    assert _executions(db, turn_id) == [(cast("int", opened["id"]), "working")]
    assert links() == 0

    provider.release.set()
    _drain()

    assert ("user", "see attached", 0, 0) in _rows(turn_id)
    assert [state for _, state in _executions(db, turn_id)] == ["completed", "completed"]
    assert links() == 1
    assert _queue(client) == []

    provider.script(_say("Got the second file."))
    reply = send_file(turn_id)
    _drain()

    assert cast("dict[str, object]", cast("dict[str, object]", reply.get_json())["result"])["queued"] is False
    assert links() == 2


# ── 6. what the user sees: the serialized thread ─────────────────────────────


@pytest.mark.usefixtures("db")
def test_a_joined_message_is_part_of_the_opener_not_the_start_of_a_reply() -> None:
    """A thread is the opener plus everything from the SECOND real user message
    on. A joined message was read by the opener's own exchange, so it must not
    count as that second message: the opener's answer stays an opener row, and
    only the genuine reply and its answer are tagged as thread replies."""
    turn_id = 7101
    opener = MessageProcessor(UserConfig(), turn_id, "question")  # only writes rows; never run
    opener_uid = opener.transcript_service.append_input(opener.raw_input)
    opener.uid = opener_uid
    opener.current_transcript_id = opener_uid
    joined_id = opener.transcript_service.append_input("one more thing", joined=True)
    answer_id = opener.transcript_service.append_assistant("Answer to both.", settled=True)

    reply = MessageProcessor(UserConfig(), turn_id, "a real reply")  # only writes rows; never run
    reply_uid = reply.transcript_service.append_input(reply.raw_input)
    reply.uid = reply_uid
    reply.current_transcript_id = reply_uid
    reply_answer_id = reply.transcript_service.append_assistant("Reply answer.", settled=True)

    messages = cast("list[dict[str, object]]", _serializer().serialize(_CHANNEL, turn_id)["messages"])
    tagged = {m["id"]: m.get("thread_message", False) for m in messages}

    assert tagged == {
        str(opener_uid): False,
        str(joined_id): False,
        str(answer_id): False,
        str(reply_uid): True,
        str(reply_answer_id): True,
    }


@pytest.mark.usefixtures("db")
def test_rich_card_in_the_answer_still_resolves_after_a_message_joined_mid_turn() -> None:
    """The model calls a rich-media tool, the user adds a message, and the
    answer cites the tool's card. The joined message continues the running
    exchange, so the card must still resolve to the call made BEFORE it arrived
    — it must not render as plain text."""
    turn_id = 7102
    mp = MessageProcessor(UserConfig(), turn_id, "Show me the northern lights")  # only writes rows; never run
    uid = mp.transcript_service.append_input(mp.raw_input)
    mp.uid = uid
    mp.current_transcript_id = uid
    step_id = mp.transcript_service.append_assistant("Fetching it.", settled=False)
    mp.current_transcript_id = step_id
    call_id = mp.tool_call_service.start("image_preview", {"file_path": "https://north.example/a.jpg"})
    assert call_id is not None
    payload = '{"url":"https://north.example/a.jpg","subtitle":"northern lights","alt":"northern lights"}'
    mp.tool_call_service.finish(
        call_id,
        f"[image_preview(status=success)]\n{payload}\n\nWrap it in <span id='image_preview_1'>x</span>.\n[end:image_preview]",
        ToolCall.DONE,
    )
    mp.transcript_service.append_input("make it brighter", joined=True)
    final_id = mp.transcript_service.append_assistant(
        "Here: <span id='image_preview_1'>Northern lights.</span>", settled=True,
    )

    messages = cast("list[dict[str, object]]", _serializer().serialize(_CHANNEL, turn_id)["messages"])
    final = next(m for m in messages if m["id"] == str(final_id))
    rich = [s for s in cast("list[dict[str, object]]", final["segments"]) if s.get("type") == "rich"]

    assert len(rich) == 1, final["segments"]
    assert cast("dict[str, object]", rich[0]["payload"])["subtitle"] == "northern lights"


# ── 7. what the model sees: the act trail ────────────────────────────────────


@pytest.mark.usefixtures("db")
def test_joined_messages_render_after_the_step_they_were_read_with_and_never_before_it() -> None:
    """The trail shows the model what it saw in the order it saw it: a message
    read after step one's tools appears after those tools and before step two's
    prose and call; a message read at the very end of the last step closes the
    trail; a message the loop has not read yet does not appear at all."""
    ch, turn = _CHANNEL, 1
    uid = _input_row(ch, turn, "question")
    a1 = _assistant_row(ch, turn, "Checking both.")
    _tool_call(a1, "weather", {"loc": "here"}, "24C here")
    _tool_call(a1, "weather", {"loc": "Sicily"}, "26C Sicily")
    _joined_row(ch, turn, "first addition")
    a2 = _assistant_row(ch, turn, "Now the forecast.")
    _tool_call(a2, "forecast", {"days": 3}, "sunny")
    _joined_row(ch, turn, "second addition")

    read_both = _bare_mp(ch, turn, uid=uid)
    joined = Transcript.joined_since(ch, turn, uid)
    assert [r.content for r in joined] == ["first addition", "second addition"]
    read_both.consumed_joins = {a1: [joined[0]], a2: [joined[1]]}
    lines = PromptService(read_both).act_trail().split("\n")

    def at(fragment: str) -> int:
        hits = [i for i, line in enumerate(lines) if fragment in line]
        assert len(hits) == 1, f"{fragment!r} should appear exactly once: {lines}"
        return hits[0]

    assert at("here") < at("Sicily") < at("user: first addition") < at("Now the forecast.") < at("forecast]")
    assert at("forecast]") < at("user: second addition") == len(lines) - 1
    assert lines[at("user: first addition")].startswith("[")

    read_first_only = _bare_mp(ch, turn, uid=uid)
    read_first_only.consumed_joins = {a1: [joined[0]]}
    trail = PromptService(read_first_only).act_trail()
    assert "user: first addition" in trail
    assert "second addition" not in trail


@pytest.mark.usefixtures("db")
def test_a_trail_with_no_joined_messages_renders_exactly_the_calls_and_interim_prose() -> None:
    """With nothing joined the trail is the plain record of the exchange: each
    step's interim prose once — not once per call it anchored — followed by its
    calls, and the final answer (no calls) adds nothing."""
    ch, turn = _CHANNEL, 1
    uid = _input_row(ch, turn, "question")
    a1 = _assistant_row(ch, turn, "Checking both places.")
    _tool_call(a1, "weather", {"loc": "here"}, "24C here")
    _tool_call(a1, "weather", {"loc": "Sicily"}, "26C Sicily")
    a2 = _assistant_row(ch, turn, "Now the forecast.")
    _tool_call(a2, "forecast", {"days": 3}, "sunny")
    _assistant_row(ch, turn, "It will be sunny.")

    trail = PromptService(_bare_mp(ch, turn, uid=uid)).act_trail()

    assert trail == "\n".join([
        "[interim_response] Checking both places.",
        '[weather] {"loc": "here"} → 24C here',
        '[weather] {"loc": "Sicily"} → 26C Sicily',
        "[interim_response] Now the forecast.",
        '[forecast] {"days": 3} → sunny',
    ])


def _joined_row(channel: str, turn_id: int, content: str) -> int:
    return cast("int", Transcript(
        channel=channel, role="user", content=content, turn_id=turn_id,
        settled=0, joined=1, xml_migrated=1, deliberation_score=0.0,
    ).save().id)
