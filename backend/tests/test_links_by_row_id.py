"""Feature tests: the chat-side links to a thread are found by transcript row
id, and a thread checkpoint never hides an exchange it did not fold.

A turn's execution records its input row, a thread's label is stored against
its opening row, and a thread checkpoint is scoped to its opening row and
records the last row it folded. These tests prove each link with more than one
thread on the channel: a new thread never waits on another, each label shows on
its own thread only, each thread checkpoint stays with its own thread, and a
checkpoint hides only the rows it folded, so a row written after it still shows.

The last two drive a real turn through the real recovery path: the provider
rejects a reply's first request for length, the reply compacts its thread and
retries. While that first request is out, another thread writes a row. The
checkpoint the compaction writes must not cover the working reply's own rows,
which it never folded, and the other thread keeps every row and has no
checkpoint, whichever side of the working thread it sits on.

The only substitution is the LLM network boundary, the same scripted double the
join tests use.
"""

import sqlite3
from collections.abc import Callable, Iterator
from typing import cast

import pytest
from flask.testing import FlaskClient

import services.provider_service as provider_service
from abilities.chat_history_compactor import ChatHistoryCompactor
from configs.channels.user import UserConfig
from contracts.params.chat_history_compactor_params_bag import ChatHistoryCompactorParamsBag
from controllers.message_processor import MessageProcessor
from exceptions import ContextLimit
from models.provider_response import ProviderResponse
from models.transcript import Transcript
from services.provider_api import ProviderApiRequest
from services.thread_gist_message_processor import maybe_ingest_gist
from tests._tool_result_harness import built
from tests.test_turn_join import (
    _drain,
    _executions,
    _finished_thread,
    _label_thread,
    _opened,
    _post,
    _Provider,
    _result,
    _rows,
    _say,
    _start_working_turn,
)

pytestmark = pytest.mark.unit

_CHANNEL = "user"

AuthedClient = tuple[FlaskClient, sqlite3.Connection, object]


@pytest.fixture
def provider(chat_provider: sqlite3.Connection, monkeypatch: pytest.MonkeyPatch) -> Iterator[_Provider]:
    double = _Provider()
    monkeypatch.setattr(provider_service, "build_client", lambda *_a, **_k: double)
    yield double
    double.release.set()  # a failed test must not strand a parked drive thread
    _drain()


def _settled_turn(user_text: str, answer: str) -> int:
    """One settled exchange on a new turn: the input row and its settled answer."""
    turn_id = Transcript.next_turn_id(None, _CHANNEL)
    Transcript(channel=_CHANNEL, role="user", content=user_text, turn_id=turn_id, settled=0, xml_migrated=1).save()
    Transcript(channel=_CHANNEL, role="assistant", content=answer, turn_id=turn_id, settled=1, xml_migrated=1).save()
    return turn_id


def _compact(mp: MessageProcessor, provider: _Provider, summary: str) -> None:
    """Fold ``mp``'s history view into a checkpoint through the real compactor,
    the model writing ``summary``."""
    provider.script(_say(summary))
    assert ChatHistoryCompactor(mp).run(built(ChatHistoryCompactorParamsBag.from_params({}))).status == "success"
    _drain()


def _labelled_thread(client: FlaskClient, provider: _Provider, question: str, label: str) -> int:
    """Open a thread through the send endpoint and run it to the end, then run
    the real label step on it, the model writing ``label``."""
    provider.script(_say("Happy to help."))
    turn_id = cast("int", _opened(_post(client, -1, question))["turn_id"])
    _drain()
    provider.script(_say(label))
    maybe_ingest_gist(_CHANNEL, turn_id, UserConfig().type_value())
    _drain()
    return turn_id


def _feed(client: FlaskClient, query: str = "") -> dict[int, object]:
    """The thread feed as ``{turn_id: label}``."""
    resp = client.get("/api/threads/all", query_string={"type": "user", "q": query})
    assert resp.status_code == 200, resp.get_data(as_text=True)
    threads = cast("list[dict[str, object]]", cast("dict[str, object]", resp.get_json())["result"])
    return {cast("int", t["turn_id"]): t["gist"] for t in threads}


def _history(mp: MessageProcessor) -> list[str]:
    return [r.content for r in mp.transcript_service.read()]


def test_a_new_thread_never_waits_while_a_reply_into_a_working_thread_queues_on_its_own_lane(
    authed_client: AuthedClient, provider: _Provider,
) -> None:
    """Two executions are working at once: a reply into a finished first
    thread, and a second thread's opening exchange. A new thread opens at once
    beside them — the main lane never waits. A reply into the second thread and
    a reply into the first each wait in the queue on their own thread's lane,
    none joins either execution, and each opens its own turn once its lane
    frees up."""
    client, db, _store = authed_client
    first = cast("int", _finished_thread(client, provider, "first question", "First answer.")["turn_id"])
    provider.script(_say("Reply answer."), _say("Second answer."))
    provider.hold_next()
    reply = _opened(_post(client, first, "reply into the first thread"))
    assert provider.entered.wait(10), "the reply never reached its provider call"
    opened = _start_working_turn(client, provider, "second question")
    second = cast("int", opened["turn_id"])
    assert second != first
    _label_thread(second)

    brand_new_turn = _opened(_post(client, -1, "brand new question"))
    waiting = [
        _result(_post(client, second, "and another")),
        _result(_post(client, first, "side question")),
    ]

    assert [w["queued"] for w in waiting] == [True, True]
    assert [w["thread_id"] for w in waiting] == [second, first]
    assert brand_new_turn["turn_id"] not in (first, second)
    assert _executions(db, second) == [(cast("int", opened["id"]), "working")]
    assert [state for _, state in _executions(db, first)] == ["completed", "working"]
    assert _executions(db, first)[-1][0] == reply["id"]
    queue = cast("dict[str, object]", client.get("/api/threads/queue?type=user").get_json())
    queued = cast("list[dict[str, object]]", cast("dict[str, object]", queue["result"])["messages"])
    assert [(m["thread_id"], m["message"]) for m in queued] == [
        (second, "and another"), (first, "side question"),
    ]
    assert all(flag == 0 for _, _, _, flag in _rows(first))
    assert ("user", "and another", 0, 1) not in _rows(second)

    provider.release.set()
    _drain()

    queue = cast("dict[str, object]", client.get("/api/threads/queue?type=user").get_json())
    assert cast("dict[str, object]", queue["result"])["messages"] == []
    assert [state for _, state in _executions(db, second)] == ["completed", "completed"]
    assert [state for _, state in _executions(db, first)] == ["completed"] * 3
    assert ("user", "and another", 0, 0) in _rows(second)
    assert ("user", "side question", 0, 0) in _rows(first)
    brand_new = db.execute(
        "SELECT DISTINCT turn_id FROM transcript WHERE channel = ? AND role = 'user' AND content = ?",
        (_CHANNEL, "brand new question"),
    ).fetchall()
    assert len(brand_new) == 1
    assert brand_new[0]["turn_id"] not in (first, second)


def test_each_thread_label_belongs_to_its_own_opening_row(
    authed_client: AuthedClient, provider: _Provider,
) -> None:
    """Two threads on the channel, each labelled by the real label step. The
    feed shows each label on its own thread only, and a search for one
    thread's label finds that thread and not the other."""
    client, _db, _store = authed_client
    trip = _labelled_thread(client, provider, "plan the trip", "Lisbon Trip Plans")
    dinner = _labelled_thread(client, provider, "what should we cook tonight", "Dinner Ideas")

    assert _feed(client) == {trip: "Lisbon Trip Plans", dinner: "Dinner Ideas"}
    assert _feed(client, "Lisbon") == {trip: "Lisbon Trip Plans"}
    assert _feed(client, "Dinner") == {dinner: "Dinner Ideas"}


def test_a_thread_checkpoint_hides_only_the_rows_it_folded(
    db: sqlite3.Connection, provider: _Provider,
) -> None:
    """A checkpoint of a thread records the last row it folded. A row written
    to the thread after the checkpoint is a later row than any it folded, so
    the next read of the thread shows it."""
    assert db is not None
    thread = _settled_turn("first question", "first answer")
    _compact(MessageProcessor(UserConfig(), turn_id=thread, raw_input="compact"), provider, "Summary of the thread.")
    assert _history(MessageProcessor(UserConfig(), turn_id=thread, raw_input="next")) == []

    Transcript(channel=_CHANNEL, role="assistant", content="late answer", turn_id=thread, settled=1, xml_migrated=1).save()

    assert _history(MessageProcessor(UserConfig(), turn_id=thread, raw_input="next")) == ["late answer"]


def test_each_thread_checkpoint_stays_with_its_own_thread(
    db: sqlite3.Connection, provider: _Provider,
) -> None:
    """Two threads each compact through the real compactor. A reply into
    either reads its own thread's checkpoint and not the other's, and a reply
    into a third thread that never compacted reads none and sees its own rows
    whole."""
    assert db is not None
    first = _settled_turn("first question", "first answer")
    second = _settled_turn("second question", "second answer")
    third = _settled_turn("third question", "third answer")
    _compact(MessageProcessor(UserConfig(), turn_id=first, raw_input="reply"), provider, "First thread summary.")
    _compact(MessageProcessor(UserConfig(), turn_id=second, raw_input="reply"), provider, "Second thread summary.")

    into_first = MessageProcessor(UserConfig(), turn_id=first, raw_input="reply")
    body = into_first.compaction_service.checkpoint("body")
    assert "First thread summary." in body and "Second thread summary." not in body
    assert _history(into_first) == []
    into_second = MessageProcessor(UserConfig(), turn_id=second, raw_input="reply")
    body = into_second.compaction_service.checkpoint("body")
    assert "Second thread summary." in body and "First thread summary." not in body
    assert _history(into_second) == []
    into_third = MessageProcessor(UserConfig(), turn_id=third, raw_input="reply")
    assert into_third.compaction_service.get() is None
    assert into_third.compaction_service.checkpoint("body") == "body"
    assert _history(into_third) == ["third question", "third answer"]


# ── a thread compaction while another thread writes ──────────────────────────


_LABEL_MARK = "Name the subject matter"


class _TooLongOnce(_Provider):
    """The scripted double, except that its first request is rejected for
    length, the way a real provider rejects an oversized payload. Just before
    rejecting it, ``meanwhile`` runs: another thread writing its row while this
    turn's request is out. A request that names the thread is answered apart
    from the script, so the label step never takes a scripted line."""

    def __init__(self, meanwhile: Callable[[], None]) -> None:
        super().__init__()
        self._meanwhile = meanwhile
        self._rejected = False

    def send(self, dto: ProviderApiRequest) -> ProviderResponse:
        if not self._rejected:
            self._rejected = True
            self._meanwhile()
            raise ContextLimit("payload exceeds the model's maximum context length")
        if _LABEL_MARK in str(getattr(dto, "system", "")):
            return _say("A thread label")
        return super().send(dto)


def _run_compacting_reply(monkeypatch: pytest.MonkeyPatch, thread: int, meanwhile: Callable[[], None]) -> None:
    """Send "working question" as a reply into ``thread`` and drive it to the
    end. Its first request is rejected for length, so it writes its hand-over,
    compacts the thread and retries: the compaction's model writes "Summary of
    the backlog." and the retry answers "working answer"."""
    double = _TooLongOnce(meanwhile)
    double.script(_say("Hand-over note."), _say("Summary of the backlog."), _say("working answer"))
    monkeypatch.setattr(provider_service, "build_client", lambda *_a, **_k: double)
    mp = MessageProcessor(UserConfig(), turn_id=thread, raw_input="working question")
    mp.begin()
    mp.result()
    _drain()
    execution = mp.turn_execution_service.latest_for_turn()
    assert execution is not None and execution.state == "completed"


def _assert_thread_keeps_the_working_exchange(thread: int) -> None:
    nxt = MessageProcessor(UserConfig(), turn_id=thread, raw_input="next")
    checkpoint = nxt.compaction_service.get()
    assert checkpoint is not None and checkpoint.content == "Summary of the backlog.", "the reply never compacted"
    history = _history(nxt)
    assert "working question" in history
    assert "working answer" in history
    assert "earlier question" not in history


def _assert_thread_untouched(thread: int, rows: list[str]) -> None:
    reader = MessageProcessor(UserConfig(), turn_id=thread, raw_input="next")
    assert reader.compaction_service.get() is None
    assert _history(reader) == rows


def test_another_thread_writing_during_a_thread_compaction_does_not_hide_the_working_reply(
    chat_provider: sqlite3.Connection, monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A reply into a thread compacts it while another thread, opened before
    it, writes a row meanwhile. The compaction folds the working thread's
    earlier rows but none of the reply's own, so the next read of the thread
    still shows the reply's question and answer; the other thread keeps both
    its rows and has no checkpoint."""
    assert chat_provider is not None
    older = Transcript.next_turn_id(None, _CHANNEL)
    Transcript(channel=_CHANNEL, role="user", content="older question", turn_id=older, settled=0, xml_migrated=1).save()
    thread = _settled_turn("earlier question", "earlier answer")

    def older_thread_answers() -> None:
        Transcript(
            channel=_CHANNEL, role="assistant", content="older interim answer", turn_id=older, settled=0, xml_migrated=1,
        ).save()

    _run_compacting_reply(monkeypatch, thread, older_thread_answers)

    _assert_thread_keeps_the_working_exchange(thread)
    _assert_thread_untouched(older, ["older question", "older interim answer"])


def test_a_newer_thread_opening_during_a_thread_compaction_does_not_hide_the_working_reply(
    chat_provider: sqlite3.Connection, monkeypatch: pytest.MonkeyPatch,
) -> None:
    """A newer thread opens while the working reply's first request is out.
    The compaction folds the working thread's earlier rows but none of the
    reply's own, so the next read of the thread still shows its question and
    answer; the newer thread keeps its row and has no checkpoint."""
    assert chat_provider is not None
    thread = _settled_turn("earlier question", "earlier answer")
    newer: list[int] = []

    def newer_thread_opens() -> None:
        newer.append(Transcript.next_turn_id(None, _CHANNEL))
        Transcript(
            channel=_CHANNEL, role="user", content="newer question", turn_id=newer[0], settled=0, xml_migrated=1,
        ).save()

    _run_compacting_reply(monkeypatch, thread, newer_thread_opens)

    assert newer == [thread + 1]
    _assert_thread_keeps_the_working_exchange(thread)
    _assert_thread_untouched(newer[0], ["newer question"])
