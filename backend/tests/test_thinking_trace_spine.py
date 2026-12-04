# Feature tests for the thinking-trace spine — persistence and prompt-carriage.
#
# Drives the real production entry point (construct inertly, ``begin()``,
# ``result()``) against the real, fully-migrated SQLite DB, with the real
# ``MessageProcessor``, ``ProviderService``, ``TranscriptService``,
# ``ToolCallService`` and ``TranscriptThinking`` all running. The only
# substitution is the LLM network boundary: ``services.provider_service.build_client``
# (the same seam ``test_message_processor_runaway_loop.py`` uses). The fake client
# replays a scripted sequence of provider responses, one per step, and records
# every ``ProviderApiRequest`` it receives so the prompt body can be inspected.
#
# Three claims:
#
# 1. A second turn (new user input) in the same channel/thread, driven through
#    a new ``MessageProcessor``, produces a first request with NO
#    ``[thinking]`` occurrence — traces are exchange-scoped and do not leak
#    across turns.
# 2. A compaction cutoff hides the traces written before it from the act trail.
# 3. The turn serializer carries each row's traces, with duration and tokens
#    summed across that row.

import sqlite3
from typing import TYPE_CHECKING, cast
from unittest.mock import patch

import pytest

from abilities.thread_compaction import ThreadCompaction
from models.provider_response import ProviderResponse
from tests.helpers import drain_background_turns

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor
    from models.transcript_thinking import TranscriptThinking

pytestmark = pytest.mark.unit

_BUILD_CLIENT = "services.provider_service.build_client"


class _RecordingProvider:
    """Replays one scripted ``ProviderResponse`` per ``send()`` call, in order,
    and records every ``ProviderApiRequest`` received.

    Past the end of the script it returns a benign terminal (no-tool, empty
    text) response — a completed ``user`` turn spawns a fire-and-forget
    thread-label turn (``_maybe_fire_gist``) that makes its own
    provider call on a daemon thread this test does not script for. This
    tolerance is benign: the spine only ever reads the request body for
    assertions inside the patched scope, and the recorded-request list grows
    only from calls made while the patch is active."""

    _TERMINAL = ProviderResponse(text="done", model="scripted-terminal", tool_calls=None)

    def __init__(self, *responses: ProviderResponse) -> None:
        self._responses = list(responses)
        self.sends = 0
        self.requests: list[object] = []

    def get_context_limit(self) -> int:
        return 200000

    def send(self, dto: object) -> ProviderResponse:
        self.requests.append(dto)
        if self.sends >= len(self._responses):
            return self._TERMINAL
        response = self._responses[self.sends]
        self.sends += 1
        return response


def _run(
    provider: _RecordingProvider, raw_input: str, *, turn_id: int = -1,
) -> "MessageProcessor":
    """Drive a real user turn to termination against *provider*, then quiesce
    any post-turn daemon turns inside the patch so the test stays hermetic."""
    from configs.channels.user import UserConfig
    from controllers.message_processor import MessageProcessor
    mp = MessageProcessor(UserConfig(), raw_input=raw_input, turn_id=turn_id)
    with patch(_BUILD_CLIENT, return_value=provider):
        mp.begin()
        mp.result()
        drain_background_turns()
    return mp


# ── helpers ───────────────────────────────────────────────────────────────────

def _assistant_rows(mp: "MessageProcessor") -> list[dict[str, object]]:
    from models.transcript import Transcript
    return [r for r in Transcript.by_turn(mp.channel, mp.turn_id) if r["role"] == "assistant"]


def _thinking_rows_by_turn(channel: str, turn_id: int) -> "list[TranscriptThinking]":
    from models.transcript_thinking import TranscriptThinking
    return TranscriptThinking.by_turn(channel, turn_id)


# ── Test 1: next-turn execution starts clean ─────────────────────────────────

def test_next_turn_execution_starts_clean(
    chat_provider: sqlite3.Connection,
) -> None:
    """A second turn (new user input) through a new ``MessageProcessor`` in
    the same channel/thread, driven against a fresh scripted provider,
    produces a first request whose user-message body contains NO
    ``[thinking]`` occurrence — traces are exchange-scoped and do not bleed
    across turns."""
    # First turn — already exercised, but we run it again to populate the
    # channel with thinking traces.
    trace_1 = "turn one reasoning"
    resp_1 = ProviderResponse(
        text="first turn done",
        model="scripted",
        tool_calls=None,
        thinking_block=trace_1,
    )
    provider_1 = _RecordingProvider(resp_1)
    mp_1 = _run(provider_1, "first turn input")
    assert mp_1.turn_id is not None

    # Verify turn 1 wrote a thinking row (sanity).
    rows = _thinking_rows_by_turn(mp_1.channel, mp_1.turn_id)
    assert len(rows) == 1
    assert rows[0].thinking_trace == trace_1

    # A reply into a thread that has no label yet launches the thread-gist
    # delegate on a daemon thread, whose own provider call would race this
    # turn's for the scripted responses below. A thread that already carries its
    # label launches nothing, so this turn is the provider's only caller.
    from models.thread import Thread
    assert Thread.set_summary(mp_1.channel, mp_1.turn_id, "first turn")

    # Second turn — fresh MP, new scripted provider.
    trace_2 = "turn two reasoning"
    resp_2 = ProviderResponse(
        text="second turn done",
        model="scripted",
        tool_calls=None,
        thinking_block=trace_2,
    )
    provider_2 = _RecordingProvider(resp_2)
    mp_2 = _run(provider_2, "second turn input", turn_id=mp_1.turn_id)
    assert mp_2.turn_id is not None

    # The first (and only) request of turn 2 must not carry any thinking trace.
    assert len(provider_2.requests) == 1, "turn 2 must be the provider's only caller"
    req_1 = provider_2.requests[0]
    messages = getattr(req_1, "messages", None)
    assert messages is not None and len(messages) >= 1
    body = cast("str", messages[0].get("content") or "")
    assert "[thinking]" not in body, (
        "turn 2's first request must not carry step-1 thinking traces"
    )

    # Turn 2's own trace must still be persisted. Both exchanges share the
    # turn (a reply forks into it), so by_turn holds both rows — the boundary
    # is prompt-side (the exchange floor), not storage-side.
    rows_2 = _thinking_rows_by_turn(mp_2.channel, mp_2.turn_id)
    assert len(rows_2) == 2
    assert rows_2[-1].thinking_trace == trace_2


# ── Test 2: compaction cutoff suppresses pre-compaction traces in act_trail ──

def test_compaction_cutoff_hides_precompaction_traces(
    chat_provider: sqlite3.Connection,
) -> None:
    """A mid-turn ``thread_compaction`` call anchors to the last
    assistant row of the turn and acts as a fence: ``PromptService.act_trail``
    must not emit any thinking traces whose anchor is at or below that
    compactor's transcript id. The test builds the state directly against the
    DB and constructs a ``PromptService`` (reusing the ``mp`` from ``_run``)
    rather than driving a real compactor turn."""
    trace_1 = "pre-compaction reasoning"
    trace_2 = "post-compaction reasoning"

    resp_1 = ProviderResponse(
        text="looking into it now",
        model="scripted",
        tool_calls=[{"name": "noop_probe", "input": {"q": "before"}}],
        thinking_block=trace_1,
    )
    resp_2 = ProviderResponse(
        text="here is the answer",
        model="scripted",
        tool_calls=None,
        thinking_block=trace_2,
    )
    provider = _RecordingProvider(resp_1, resp_2)

    mp = _run(provider, "investigate this")

    from services.prompt_service import PromptService

    assistant_rows = _assistant_rows(mp)
    last_assistant_id = cast("int", assistant_rows[-1]["id"])

    # Insert a synthetic compactor tool call anchored to the last assistant
    # row, mirroring how a real compaction call lands in the DB.
    from models.tool_call import ToolCall
    from services.time_utils import utc_now

    now = utc_now().isoformat()
    ToolCall(
        transcript_id=last_assistant_id,
        tool_name=ThreadCompaction.NAME,
        params='{"reason": "mid-turn"}',
        result="",
        summary="",
        created_at=now,
        ended_at=now,
        state=ToolCall.DONE,
    ).save()

    rendered = PromptService(mp).act_trail()

    # The compactor's transcript_id is the cutoff; anything anchored at or
    # below it must be excluded from the trail, including thinking traces.
    assert "[thinking]" not in rendered, (
        "act_trail must not emit thinking traces anchored at or below the compactor"
    )
    assert trace_1 not in rendered, (
        "pre-compaction trace must be hidden by the compactor cutoff"
    )


# ── Test 3: serializer carries thinking sums per row ─────────────────────────

def test_serializer_carries_thinking_sums(
    chat_provider: sqlite3.Connection,
) -> None:
    """After a multi-step turn with thinking traces on multiple assistant
    rows, the turn serializer (``TurnSerializerService.serialize``, the same
    entry point used by ``GET /api/threads``) must project each row's
    thinking rows into ``msg["thinking"]`` with traces in row order and
    ``duration_ms`` / ``tokens`` equal to the sum across that row's anchor.
    Rows without thinking rows must not carry a ``"thinking"`` key at all."""
    trace_1 = "step one reasoning"
    trace_2a = "step two reasoning part a"
    trace_2b = "step two reasoning part b"
    trace_3 = "final settle reasoning"

    resp_1 = ProviderResponse(
        text="looking into it now",
        model="scripted",
        tool_calls=[{"name": "noop_probe", "input": {"q": "first"}}],
        thinking_block=trace_1,
    )
    # Step 2 fires two thinking passes — two separate ProviderResponse calls
    # are NOT needed: the model returns one thinking_block per response. To
    # get two thinking rows on the SAME assistant transcript, we drive a
    # second tool-call step (resp_2) whose assistant row then accumulates
    # both traces because the spine writes one transcript_thinking row per
    # provider call that produced a thinking_block.
    resp_2 = ProviderResponse(
        text="got more info",
        model="scripted",
        tool_calls=[{"name": "noop_probe", "input": {"q": "second"}}],
        thinking_block=trace_2a,
    )
    resp_3 = ProviderResponse(
        text="one more step",
        model="scripted",
        tool_calls=[{"name": "noop_probe", "input": {"q": "third"}}],
        thinking_block=trace_2b,
    )
    resp_4 = ProviderResponse(
        text="here is the answer",
        model="scripted",
        tool_calls=None,
        thinking_block=trace_3,
    )
    provider = _RecordingProvider(resp_1, resp_2, resp_3, resp_4)

    mp = _run(provider, "investigate this")

    from services.turn_serializer_service import get_service as _serializer

    result = _serializer().serialize(mp.channel, mp.turn_id)
    messages = cast("list[dict[str, object]]", result["messages"])

    # Build a map from transcript id to thinking rows for independent checks.
    thinking_rows = _thinking_rows_by_turn(mp.channel, mp.turn_id)
    from models.transcript import Transcript

    all_rows = Transcript.by_turn(mp.channel, mp.turn_id)
    by_id: dict[int, dict[str, object]] = {cast("int", r["id"]): r for r in all_rows}

    # Each message's transcript id.
    msg_ids = [cast("str", m["id"]) for m in messages]
    assert len(msg_ids) == len(all_rows), "serializer must return one message per transcript row"

    checked = 0
    for msg in messages:
        # Serialized message ids are strings (see _base_message); convert back
        # so the lookups below actually run rather than skipping every row.
        tid = int(cast("str", msg["id"]))
        assert tid in by_id, f"serialized message id {tid} has no transcript row"
        checked += 1

        has_thinking = "thinking" in msg
        row_thinking = [r for r in thinking_rows if r.transcript_id == tid]

        if row_thinking:
            assert has_thinking, (
                f"transcript row {tid} has thinking rows but msg has no 'thinking' key"
            )
            thinking = cast("dict[str, object]", msg["thinking"])
            traces = cast("list[str]", thinking["traces"])
            assert traces == [r.thinking_trace for r in row_thinking], (
                f"traces for row {tid} must be in row order"
            )
            total_duration = sum(r.duration_ms for r in row_thinking)
            total_tokens = sum(r.tokens for r in row_thinking)
            assert cast("int", thinking["duration_ms"]) == total_duration, (
                f"duration_ms for row {tid} must equal the sum of its traces"
            )
            assert cast("int", thinking["tokens"]) == total_tokens, (
                f"tokens for row {tid} must equal the sum of its traces"
            )
        else:
            assert not has_thinking, (
                f"transcript row {tid} has no thinking rows but msg carries 'thinking'"
            )

    assert checked == len(all_rows), "every serialized message must be checked"
