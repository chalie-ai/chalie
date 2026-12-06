"""Feature test: the ``context_size`` TurnSignal — the context ring's live feed.

``MessageProcessor`` is the one place that knows which of a turn's answers it
KEPT: :meth:`MessageProcessor._send_fitting` hands back a kept response only —
every answer a send brought back is kept now, and only a provider refusal turns
into ``ContextLimit`` there — and ``ProviderService.send`` pushes NOTHING about
context. The reading is that answer's own reported occupancy over the window the
send was made against. So the processor
reports it, once per kept response (the only moments the reading moves), and
stamps the same number on the thread's own row: that row, not the wire, is what
every thread payload and the pre-emptive compaction read it from.

Drives the real production entry point (construct inertly, ``begin()``,
``result()`` — what ``MessageProcessor.process()`` does) against the real,
fully-migrated SQLite DB, with the real ``ProviderService``, ``TurnSignal``,
``MessageProcessor.push_websocket`` gate and ``Websocket`` fan-out all running.
The frames are observed through the REAL socket registry via an in-process client
implementing the broker's ``send(str)`` Protocol — the same seam the WS route uses
— so a dropped frame or a missing payload key fails loud. The only substitution is
the LLM network boundary: ``services.provider_service.build_client`` (the exact
seam ``test_message_processor_runaway_loop.py`` uses).

Four claims, one per branch the emit site actually carries:

1. a ``user`` turn emits ``context_size`` carrying the fraction (the answer's
   occupancy over its window) plus the ``turn_id``/``type`` the store keys off —
   and the thread's row is stamped with the same number;
2. a client honoring the real wire contract reads as the disjoint-sum occupancy,
   never the uncached remainder alone;
3. a background turn (``MemoryHygieneConfig`` — the daily memory pass, a model
   turn on its own channel with ``BROADCASTS_STATE = False``, history NOT
   suppressed) emits NONE, while its CHAT call demonstrably still happened —
   proving the silence is the ``push_websocket`` gate, not a turn that never ran;
4. a provider that reports no token count is SILENT and stores NOTHING, rather
   than emitting a fabricated 0, which would render as a real, empty ring.

The stored number is also read the other way round: at the head of a fresh
exchange, a thread already at the wall folds its settled history to a
checkpoint BEFORE the exchange's first request is built (see the pre-emptive
section at the foot of this file).
"""

import json
import sqlite3
from typing import cast
from unittest.mock import patch

import pytest

from abilities.thread_compaction import ThreadCompaction, ThreadCompactionConfig
from configs.channels.memory_hygiene import MemoryHygieneConfig
from configs.channels.user import UserConfig
from controllers import message_processor
from controllers.message_processor import MessageProcessor
from models.provider_response import ProviderResponse
from models.thread import Thread
from models.tool_call import ToolCall
from models.transcript import Transcript
from services.processor_config import ProcessorConfig
from services.provider_api import ProviderApiResponse
from services.websocket import Websocket
from tests.helpers import drain_background_turns, is_label_request

pytestmark = [pytest.mark.unit, pytest.mark.usefixtures("chat_provider")]

# ProviderService builds its thin transport client via this factory call — the
# real network boundary (see test_message_processor_runaway_loop.py).
_BUILD_CLIENT = "services.provider_service.build_client"

#: The window the fraction is taken against. ``ProviderService.context_limit``
#: reads it from the pinned ``providers.context_window`` the ``chat_provider``
#: fixture seeds (``conftest.SEEDED_CONTEXT_WINDOW``); the client below declares
#: the same number, so neither the row nor the transport can be quietly replaced
#: by a different window without the asserted fraction moving. Deliberately BELOW
#: ``MAX_CONTEXT_WINDOW`` (200_000): a silently-substituted cap would read
#: 200_000 and the fraction would fail.
_WINDOW = 120_000
_TOKENS_IN = 4_321
# Distinct, odd values so the asserted occupancy (their disjoint sum) can only
# arise from summing all three counters — not from any one alone.
_CACHE_READ = 1_000
_CACHE_CREATE = 79


class _RecordingClient:
    """A real socket-registry subscriber: implements the registry's ``send(str)``
    Protocol and captures every broadcast frame — the inspectable surface the
    context ring renders from."""

    def __init__(self) -> None:
        self.frames: list[dict[str, object]] = []

    def close(self) -> None:
        """Nothing to release: the captured frames stay readable after the registry lets go."""

    def send(self, data: str) -> None:
        self.frames.append(json.loads(data))

    def context_frames(self) -> list[dict[str, object]]:
        return [f for f in self.frames if f.get("status") == "context_size"]


class _TokenReportingProvider:
    """A real functional double at the network boundary: implements the thin
    client protocol (``get_context_limit``/``send``)
    and answers every send with one benign terminal response (non-empty text,
    no tool calls), counting the sends: one kept CHAT answer is one expected
    reading. A user turn that ends on its first reply makes one. The call that
    names the thread once the turn ends carries no reading for the thread and is
    not counted. The text must be non-empty: an empty completion trips the
    processor's empty-completion steer, which re-sends. ``tokens_input=None``
    models a provider whose native payload exposes no usage counter."""

    def __init__(self, tokens_input: int | None = _TOKENS_IN) -> None:
        self._tokens_input = tokens_input
        self.sends = 0

    def get_context_limit(self) -> int:
        return _WINDOW

    def send(self, dto: object) -> ProviderResponse:
        if not is_label_request(dto):
            self.sends += 1
        return ProviderResponse(
            text="ok.",
            model="scripted-context-size",
            tool_calls=None,
            tokens_input=self._tokens_input,
        )


class _WireReplyProvider:
    """Speaks the REAL thin-client wire contract: ``send()`` returns the
    ``ProviderApiResponse`` dataclass exactly as every ``llm_clients/*`` client
    does — NOT the ``ProviderResponse`` model the other doubles in this suite
    answer with. That model-shaped shortcut is the blind spot that let the
    ``ProviderService.send()`` seam ship without a runtime conversion: the
    wire class has no ``context_tokens``, so an unconverted reply crashed every
    live turn while model-returning doubles kept the suite green. All
    three prompt-side counters are set so the asserted occupancy can only be
    their disjoint sum. The call that names the thread once the turn ends carries
    no reading for the thread and is not counted."""

    def __init__(self) -> None:
        self.sends = 0

    def get_context_limit(self) -> int:
        return _WINDOW

    def send(self, dto: object) -> ProviderApiResponse:
        if not is_label_request(dto):
            self.sends += 1
        return ProviderApiResponse(
            text="ok.",
            model="scripted-wire-reply",
            tool_calls=None,
            tokens_input=_TOKENS_IN,
            tokens_cache_read=_CACHE_READ,
            tokens_cache_create=_CACHE_CREATE,
        )


def _run(
    config: ProcessorConfig,
    provider: "_Provider",
    raw_input: str,
    turn_id: int = -1,
) -> tuple[MessageProcessor, _RecordingClient]:
    """Drive a real turn on *config* to termination against *provider* with a live
    socket registered, then quiesce any post-turn daemon turns inside the patch so
    the test stays hermetic. Returns the turn and the socket that watched it.

    ``turn_id`` stays at the ``-1`` sentinel to OPEN a thread; a real id sends the
    message as the next exchange of that existing thread. ``_Provider`` is the
    union declared with the doubles below."""
    client = _RecordingClient()
    Websocket._connect(client)
    try:
        mp = MessageProcessor(config, turn_id=turn_id, raw_input=raw_input)  # inert (I2)
        with patch(_BUILD_CLIENT, return_value=provider):
            mp.begin()
            mp.result()
            drain_background_turns()
    finally:
        Websocket._disconnect(client)
    return mp, client


def test_user_turn_pushes_and_stores_context_size(db: sqlite3.Connection) -> None:
    """A user turn's kept answer reports the ring's number on the wire: the
    answer's occupancy over the window it was sent against, addressed by the
    ``type``/``turn_id`` pair the store keys off (``stores/contextSize.ts``). It
    carries the FRACTION, not tokens and a window — no surface recomputes it. The
    thread's own row holds the same number, which is what a thread payload hands
    the surface when it refetches and what a fresh exchange weighs before its
    first send."""
    assert db is not None  # fixture taken for its binding side effect (real DB gateway)
    provider = _TokenReportingProvider()

    mp, client = _run(UserConfig(), provider, "how full is my context")

    assert provider.sends >= 1, "turn never reached the provider — silence proves nothing"
    frames = client.context_frames()
    assert len(frames) == provider.sends, f"expected exactly one reading per kept answer, got {frames!r}"
    for frame in frames:
        assert frame["context_size"] == pytest.approx(_TOKENS_IN / _WINDOW)
        assert frame["turn_id"] == mp.turn_id
        assert frame["type"] == "user"
    stored = Thread.of("user", mp.turn_id)
    assert stored is not None, "the turn has no thread row — the reading was stored nowhere"
    assert stored.context_size == pytest.approx(_TOKENS_IN / _WINDOW)


def test_wire_contract_reply_is_read_as_occupancy(db: sqlite3.Connection) -> None:
    """A client honoring the real wire contract still completes the turn, and the
    reading is OCCUPANCY — ``tokens_input`` plus both cache counters, the disjoint
    sum ``ProviderResponse.context_tokens`` states — never the uncached remainder
    alone. Every real client returns the wire dataclass, so this is the path every
    live send takes; the model-returning doubles above cannot cover it."""
    assert db is not None
    provider = _WireReplyProvider()

    _mp, client = _run(UserConfig(), provider, "how full is my context")

    assert provider.sends >= 1, "turn never reached the provider — silence proves nothing"
    frames = client.context_frames()
    assert len(frames) == provider.sends, f"expected exactly one reading per kept answer, got {frames!r}"
    for frame in frames:
        assert frame["context_size"] == pytest.approx(
            (_TOKENS_IN + _CACHE_READ + _CACHE_CREATE) / _WINDOW
        )
        assert frame["type"] == "user"


def test_background_turn_emits_no_context_size(db: sqlite3.Connection) -> None:
    """A background turn stays silent — the ``push_websocket`` gate
    (``BROADCASTS_STATE``) is the only thing between it and the wire.

    ``MemoryHygieneConfig`` runs a real model turn — the same CHAT provider
    call a chat turn makes — on its own channel, with ``BROADCASTS_STATE =
    False`` and history NOT suppressed, so the emit site itself would have
    produced a frame. A subtask would not do: its channel streams to the subagent's
    own transcript view by design. The call demonstrably happened (``sends``), which
    is what makes this silence the gate rather than a turn that never reached a
    provider."""
    assert db is not None
    provider = _TokenReportingProvider()

    _mp, client = _run(MemoryHygieneConfig(), provider, "tidy yesterday's memories")

    assert provider.sends >= 1, "background turn never reached the provider — silence proves nothing"
    assert client.context_frames() == []


def test_provider_reporting_no_tokens_is_silent_not_zero(db: sqlite3.Connection) -> None:
    """A provider whose reply carries no token count emits NOTHING and stores
    NOTHING rather than a fabricated ``context_size=0``: the surface hides a ring
    it has no reading for, whereas a 0 would render as a real, empty context. The
    CHAT call still happened — the emit site's ``is not None`` check is what
    withholds the frame and the write."""
    assert db is not None
    provider = _TokenReportingProvider(tokens_input=None)

    mp, client = _run(UserConfig(), provider, "how full is my context")

    assert provider.sends >= 1, "turn never reached the provider — silence proves nothing"
    assert client.context_frames() == []
    # A user turn is otherwise live on the wire: proving frames DID flow rules out
    # a dead socket faking the silence above.
    assert client.frames != [], "no frames at all — the socket, not the guard, was silent"
    assert all("context_size" not in f for f in client.frames)
    stored = Thread.of("user", mp.turn_id)
    assert stored is not None, "the turn has no thread row at all"
    assert stored.context_size is None, "no reading must leave the column NULL, not 0"


# --- the stored reading read the other way: pre-emptive thread compaction -----
#
# A thread's stored ``context_size`` is the one size the thread keeps, and the
# next exchange weighs it BEFORE it sends anything: above the processor's
# pre-emptive threshold the growth check that normally stays ahead of a wall
# cannot fire yet (it needs an answer of THIS exchange to have landed), so the
# thread's settled history is folded to a checkpoint in ``_setup``, and the
# exchange's first model request opens from that checkpoint.
#
# The threshold is read off the source under test rather than copied: a quietly
# moved number moves the boundary case with it instead of leaving it vacuous.

_PREEMPTIVE_AT = message_processor._PREEMPTIVE_COMPACTION_AT
_ABOVE = _PREEMPTIVE_AT + 0.05  # strictly over the line

#: A reading this exchange's own answer reports: inside the exchange's safe
#: window (so the exchange is never forced into the wall ladder itself) yet
#: clear of the seeded value, so the stored number can only have been rewritten.
_TOKENS_KEPT = int(_WINDOW * (_PREEMPTIVE_AT + 0.04))

_FIRST_MESSAGE = "the very first thing I asked in this thread"
_FIRST_ANSWER = "the very first answer this thread kept"
_SECOND_MESSAGE = "the follow-up I am now sending into that same thread"
_SECOND_ANSWER = "the answer kept once the thread had been folded"

#: How the double below recognises the fold pass: the opening line of its OWN
#: system prompt, read off the config rather than copied, so a reworded prompt
#: stops matching in the open instead of the fold being served as the main turn.
_COMPACTION_MARK = ThreadCompactionConfig().system_prompt.splitlines()[0]
_CHECKPOINT = "CHECKPOINT-SENTINEL the settled history of this thread, folded"
#: The wrapper ``CompactionService.checkpoint`` puts around a checkpoint when the
#: history read opens from one — its presence proves the request was built FROM
#: the checkpoint row, not merely shown the fold's tool-call result.
_CHECKPOINT_ENVELOPE = "### Checkpoint - What you were previously discussing / doing"


def _system_of(dto: object) -> str:
    system = getattr(dto, "system", "")
    return system if isinstance(system, str) else ""


def _body_of(dto: object) -> str:
    """Every message body on a request DTO, joined — read whole rather than
    indexed so an extra framing message can never silently hide the payload."""
    messages = cast("list[dict[str, object]]", getattr(dto, "messages", None) or [])
    return "\n".join(str(m.get("content") or "") for m in messages)


class _FoldAwareProvider:
    """A real functional double at the network boundary: implements the thin
    client protocol and records the ORDER of every non-label send as
    ``"fold"``/``"step"``. That order is how "before the first step request" is
    stated — the fold has to be the exchange's first entry, and the bodies of
    the step requests it was sent are kept so what the model actually saw can be
    read back.

    The fold pass is answered with a sentinel summary; every step is answered
    with one benign terminal reply (non-empty text, no tool calls), so an
    exchange is exactly one step. The thread-naming call carries no reading for
    the thread and is not recorded."""

    def __init__(self, text: str = "ok.", tokens_input: int | None = _TOKENS_IN) -> None:
        self._text = text
        self._tokens_input = tokens_input
        self.calls: list[str] = []
        self.step_bodies: list[str] = []

    def get_context_limit(self) -> int:
        return _WINDOW

    def send(self, dto: object) -> ProviderResponse:
        if is_label_request(dto):
            return ProviderResponse(text="a topical thread label", model="scripted-label", tool_calls=None)
        if _COMPACTION_MARK in _system_of(dto):
            self.calls.append("fold")
            return ProviderResponse(
                text=_CHECKPOINT, model="scripted-thread-compaction", tool_calls=None, tokens_input=None,
            )
        self.calls.append("step")
        self.step_bodies.append(_body_of(dto))
        return ProviderResponse(
            text=self._text, model="scripted-step", tool_calls=None, tokens_input=self._tokens_input,
        )


_Provider = _TokenReportingProvider | _WireReplyProvider | _FoldAwareProvider


def _settled_answers(turn_id: int) -> int:
    """How many settled assistant rows the thread holds — proof an exchange
    completed and its answer was kept, rather than a turn that never landed."""
    return Transcript.filter("turn_id", turn_id).filter("role", "assistant").filter("settled", 1).count()


def _fold_calls(mp: MessageProcessor) -> list[str]:
    """The ``thread_compaction`` calls THIS exchange recorded (its own input row
    up: an earlier exchange's fold stays in the DB and is not this one's)."""
    return [
        call.tool_name
        for call in ToolCall.by_exchange("user", mp.turn_id, cast("int", mp.uid))
        if call.tool_name == ThreadCompaction.NAME
    ]


def _settled_thread(answer: str, tokens_input: int | None = _TOKENS_IN) -> int:
    """One completed, kept exchange on a fresh ``user`` thread — the settled
    history a pre-emptive fold eats — and return the thread's id.

    ``tokens_input=None`` models a provider that reports no count, which leaves
    the thread with NO stored reading at all."""
    mp, _client = _run(UserConfig(), _FoldAwareProvider(text=answer, tokens_input=tokens_input), _FIRST_MESSAGE)
    thread = mp.turn_id
    assert _settled_answers(thread) == 1, "the seed exchange left no kept answer"
    return thread


def test_thread_above_the_threshold_folds_before_its_first_send(db: sqlite3.Connection) -> None:
    """A thread stored above the threshold is folded in ``_setup`` — before the
    exchange's first request is ever built: the fold is the FIRST thing the
    client is sent for the exchange, the exchange carries a ``thread_compaction``
    tool call, and the first step request opens from the checkpoint instead of
    carrying the settled history."""
    assert db is not None
    thread = _settled_thread(_FIRST_ANSWER)
    Thread.set_context_size("user", thread, _ABOVE)

    provider = _FoldAwareProvider(text=_SECOND_ANSWER, tokens_input=_TOKENS_KEPT)
    mp, _client = _run(UserConfig(), provider, _SECOND_MESSAGE, turn_id=thread)

    assert provider.calls == ["fold", "step"], f"the fold did not precede the step: {provider.calls!r}"
    assert _fold_calls(mp) == [ThreadCompaction.NAME], "no thread_compaction call on the exchange"
    body = provider.step_bodies[0]
    assert _CHECKPOINT_ENVELOPE in body, "the step did not open from a checkpoint row"
    assert _CHECKPOINT in body, "the checkpoint row does not carry the fold's summary"
    assert _FIRST_MESSAGE not in body, "the fold left the settled question in the request"
    assert _FIRST_ANSWER not in body, "the fold left the settled answer in the request"


def test_thread_at_the_threshold_does_not_fold(db: sqlite3.Connection) -> None:
    """The threshold is STRICT: a thread sitting exactly on the line is a thread
    that still fits, so the step goes out first and no fold request is made at
    all. Copying the comparison as ``>=`` would fold here, and this is what says
    so."""
    assert db is not None
    thread = _settled_thread(_FIRST_ANSWER)
    Thread.set_context_size("user", thread, _PREEMPTIVE_AT)

    provider = _FoldAwareProvider(text=_SECOND_ANSWER)
    mp, _client = _run(UserConfig(), provider, _SECOND_MESSAGE, turn_id=thread)

    assert provider.calls == ["step"], f"the step did not go out first: {provider.calls!r}"
    assert _fold_calls(mp) == [], "a thread on the line must not be folded"
    body = provider.step_bodies[0]
    assert _CHECKPOINT_ENVELOPE not in body, "no checkpoint row should exist for this thread"
    assert _FIRST_MESSAGE in body, "the settled history below the line must still be carried"


def test_thread_without_a_reading_does_not_fold(db: sqlite3.Connection) -> None:
    """A thread with NO stored reading — one whose provider reports no token
    count — has nothing to weigh, so it is not folded on a guess: no fold
    request, no ``thread_compaction`` call, the step goes out first."""
    assert db is not None
    thread = _settled_thread(_FIRST_ANSWER, tokens_input=None)
    stored = Thread.of("user", thread)
    assert stored is not None and stored.context_size is None, "the seed left no reading to weigh"

    provider = _FoldAwareProvider(text=_SECOND_ANSWER)
    mp, _client = _run(UserConfig(), provider, _SECOND_MESSAGE, turn_id=thread)

    assert provider.calls == ["step"], f"the step did not go out first: {provider.calls!r}"
    assert _fold_calls(mp) == [], "a thread with no reading must not be folded"
    assert _FIRST_MESSAGE in provider.step_bodies[0]


def test_the_folded_exchanges_answer_overwrites_the_stored_reading(db: sqlite3.Connection) -> None:
    """The stored number is a reading, not a verdict: the exchange it sent to
    the fold completes and its kept answer stamps the thread row with THAT
    occupancy, so the next exchange weighs the current truth and the same thread
    is not folded again off a number that no longer describes it."""
    assert db is not None
    thread = _settled_thread(_FIRST_ANSWER)
    Thread.set_context_size("user", thread, _ABOVE)

    provider = _FoldAwareProvider(text=_SECOND_ANSWER, tokens_input=_TOKENS_KEPT)
    mp, _client = _run(UserConfig(), provider, _SECOND_MESSAGE, turn_id=thread)

    assert provider.calls == ["fold", "step"], f"the fold did not precede the step: {provider.calls!r}"
    assert _settled_answers(thread) == 2, "the folded exchange left no kept answer of its own"
    stored = Thread.of("user", mp.turn_id)
    assert stored is not None, "the turn has no thread row — the reading was stored nowhere"
    assert stored.context_size == pytest.approx(_TOKENS_KEPT / _WINDOW), "the row must hold this exchange's reading"
    assert stored.context_size != _ABOVE, "the pre-fold reading must not survive the exchange that folded for it"
