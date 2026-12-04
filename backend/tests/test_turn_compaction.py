"""Feature test: turn compaction — the turn folds its own steps.

A turn that has run tool calls carries them in its act trail: each call with the
result the model was shown, plus the prose and the thinking written around them.
When the context runs out mid-turn, the MessageProcessor's ladder decides which
fold to run, in one order:

1. a ``suppress_history`` config has nothing to fold — the exception goes out;
2. this exchange has calls the last fold left standing — fold the TURN:
   ``TurnCompactionService`` asks the model to write itself a first-person
   summary of those steps, kept on the processor and nowhere else;
3. nothing of the turn's own to fold (step 0, or a turn holding only its
   summary) — fold the THREAD: dispatch ``thread_compaction``.

Seven claims, one per branch the fold actually carries:

1. a refusal with no calls to fold goes straight to the thread compactor, and no
   turn-compaction pass is sent at all;
2. a refusal with calls to fold folds the turn instead: the fold pass is sent,
   and the thread's history is left alone — no compaction marker is recorded;
3. the fold writes nothing the user could see: no ``role='compaction'``
   transcript row, no extra ``tool_calls`` row; the summary lands on
   ``mp.turn_compaction``;
4. a ``suppress_history`` processor gets no ladder and the exception comes back;
5. the body is laid out as ``## Task`` / ``## Earlier summary`` / ``## Tool
   calls``, each call rendered ``[tool] params → result`` as the act trail
   renders it, and a second fold carries the first summary forward;
6. the floors: a thread-compaction marker in this exchange and the highest call
   of the last turn fold both drop the calls before them, and a call from an
   earlier exchange never rides along; the task line is the newest message of
   the turn, a join included;
7. the frame: with a fold on the turn, the user and schedule prompts carry
   ``## Work so far`` around it; without one, they carry nothing. And the act
   trail drops a folded call with its interim prose and its thinking trace.

Drives the real production entry points against the real, fully-migrated SQLite
DB, with the real ``ProviderService``, ``MessageProcessor`` step loop, dispatcher
and ``TurnExecution`` state machine running. The only substitution is the LLM
network boundary — ``services.provider_service.build_client``, the same seam
``test_context_limit_recovery.py`` uses — because the point is to script when the
provider refuses a request for length. The body, floor and trail claims need no
model: they read the request body and the prompt the turn builds from real rows.
"""

import sqlite3
from typing import cast
from unittest.mock import patch

import pytest

from abilities._turn_compaction_config import TurnCompactionConfig
from abilities.thread_compaction import ThreadCompactionConfig, ThreadCompaction
from configs.channels.scheduled import ScheduledConfig
from configs.channels.user import UserConfig
from configs.enums.channels import Channel
from controllers.message_processor import MessageProcessor
from exceptions import ContextLimit, TurnCompactionFailed
from models.provider_response import ProviderResponse
from models.tool_call import ToolCall
from models.transcript import Transcript
from models.transcript_thinking import TranscriptThinking
from services.time_utils import utc_now
from services.turn_compaction_service import TurnCompactionService
from tests.helpers import drain_background_turns

pytestmark = [pytest.mark.unit, pytest.mark.usefixtures("chat_provider")]

_BUILD_CLIENT = "services.provider_service.build_client"

#: Deliberately below MAX_CONTEXT_WINDOW so an asserted window can only have come
#: from the source under test, never from a silently-substituted ceiling.
_CLIENT_WINDOW = 120_000

#: How the double tells the two compactions apart: each pass is identified by the
#: opening line of its OWN system prompt, read off the config rather than copied.
#: A reworded prompt would otherwise stop matching in silence, and the pass would
#: fall through to the main-turn branch and be refused as the main turn.
_TURN_COMPACTION_MARK = TurnCompactionConfig().system_prompt.splitlines()[0]
_COMPACTION_MARK = ThreadCompactionConfig().system_prompt.splitlines()[0]


def _compaction_markers() -> int:
    """How many ``thread_compaction`` calls exist right now.

    ``DispatchService._execute`` opens the ``tool_calls`` row via
    ``tool_call_service.start`` BEFORE the ability runs, so this counts from the
    instant the thread compaction is dispatched. Safe to call from another
    thread: ``Model._bound_connection()`` re-derives the CALLING thread's
    connection on every access rather than freezing one.
    """
    return ToolCall.filter("tool_name", ThreadCompaction.NAME).count()


def _channel_calls(db: sqlite3.Connection, channel: str) -> int:
    """How many ``tool_calls`` rows belong to *channel*'s transcript right now.

    A tool call has no channel of its own — it hangs off the transcript row it
    was anchored to — so the only honest count joins through ``transcript``."""
    return cast(
        "int",
        db.execute(
            "SELECT COUNT(*) FROM tool_calls WHERE transcript_id IN "
            "(SELECT id FROM transcript WHERE channel = ?)",
            (channel,),
        ).fetchone()[0],
    )


def _system_of(dto: object) -> str:
    system = getattr(dto, "system", "")
    return system if isinstance(system, str) else ""


def _body_of(dto: object) -> str:
    """Every message body on a request DTO, joined — read whole rather than
    indexed so an extra framing message can never silently hide the payload."""
    messages = cast("list[dict[str, object]]", getattr(dto, "messages", None) or [])
    return "\n".join(str(m.get("content") or "") for m in messages)


class _CompactionProvider:
    """A real functional double at the network boundary: implements the thin
    client protocol and scripts when the provider refuses a request for length.

    The refusal is addressed by CONTENT, not by call index: a compaction pass is
    always served, and the main turn is refused for its first ``main_rejections``
    sends. Expressing it this way is what makes "two folds happen" a statement
    about the turn rather than a hand-counted list of call slots.

    Refusal comes from ``send`` rather than from anything measured before it,
    because that is the only shape a real one has: the provider is the sole
    authority on whether a request fit. Nothing in this path — production or
    double — sizes a payload.

    Records every turn-compaction body it is sent, so a test can say what the
    fold was shown and how many times it was asked.
    """

    def __init__(self, main_rejections: int = 1, fold_text: str = "I folded my steps.") -> None:
        self._main_rejections = main_rejections
        self._fold_text = fold_text
        self.fold_bodies: list[str] = []
        self.compaction_sends = 0

    def get_context_limit(self) -> int:
        return _CLIENT_WINDOW

    def send(self, dto: object) -> ProviderResponse:
        system = _system_of(dto)
        if _TURN_COMPACTION_MARK in system:
            self.fold_bodies.append(_body_of(dto))
            return ProviderResponse(
                text=self._fold_text, model="scripted-turn-compaction",
                tool_calls=None, tokens_input=None,
            )
        if _COMPACTION_MARK in system:
            self.compaction_sends += 1
            return ProviderResponse(
                text="## Now\nthe compacted checkpoint", model="scripted-thread-compaction",
                tool_calls=None, tokens_input=None,
            )
        if self._main_rejections > 0:
            self._main_rejections -= 1
            # No MessageProcessor: a client has no turn. ProviderService attaches
            # one before the handler sees it.
            raise ContextLimit("payload exceeds the model's maximum context length")
        return ProviderResponse(
            text="answered after making room", model="scripted-main",
            tool_calls=None, tokens_input=None,
        )


def _row(channel: str, turn_id: int, role: str, content: str, settled: int = 0) -> int:
    """Save one transcript row and return its id.

    ``settled`` defaults to 0: a mid-turn row is unsettled, and only a turn's
    terminal reply is stamped. A prior, finished turn needs ``settled=1`` on its
    reply or the history read has no floor to show that turn on."""
    return cast("int", Transcript(
        channel=channel, role=role, content=content, turn_id=turn_id,
        settled=settled, xml_migrated=1, deliberation_score=0.0,
    ).save().id)


def _call(transcript_id: int, tool_name: str, result: str, params: str = "{}") -> int:
    """Save one finished tool call anchored to *transcript_id*; return its id."""
    now = utc_now().isoformat()
    return cast("int", ToolCall(
        transcript_id=transcript_id, tool_name=tool_name, params=params,
        result=result, summary="", created_at=now, ended_at=now, state=ToolCall.DONE,
    ).save().id)


def _reader(channel: str, turn_id: int, uid: int, raw_input: str) -> MessageProcessor:
    """An inert processor carrying the identity of the turn being folded.

    Built through the real constructor, so the reads the fold performs run
    through the real services against the real rows; the identity fields are set
    afterwards because the rows were seeded directly. ``turn_id`` is left at the
    fresh-turn sentinel on construction, so a channel other than ``user`` stays
    on the MAIN history axis — the axis ``transcript_service.read()`` and the
    compaction watermark agree on.
    """
    mp = MessageProcessor(ScheduledConfig(), raw_input=raw_input)
    mp.channel = channel
    mp.turn_id = turn_id
    mp.uid = uid
    return mp


def _limit(mp: MessageProcessor) -> ContextLimit:
    """The exception ``ProviderService.send`` would hand the ladder: the turn it
    hit, the window it was sent against, what the answer reported."""
    return ContextLimit(
        "payload exceeds the model's maximum context length", mp,
        window=_CLIENT_WINDOW, measured=110_000,
    )


def test_nothing_to_fold_goes_to_the_thread_compactor(db: sqlite3.Connection) -> None:
    """Step 0: a refusal before this exchange ran a tool folds the THREAD.

    There are no steps of the turn's own to summarize, so a fold pass would be
    sent for nothing — and it could not fit either: the ladder's bound would
    never bind. What lands instead is the thread compactor, the same
    dispatch the exception used to fire itself.
    """
    assert db is not None
    channel, turn_id = "web:ladder-step-zero", 11
    # A prior, finished exchange: the thread compactor folds settled history, and
    # a thread whose only row is this turn's in-flight input has none — it records
    # its marker and sends nothing to the model (``_fit_compaction_input`` no-ops
    # on an empty read). The fold this test asks for needs a turn behind it.
    _row(channel, turn_id - 1, "user", "what is the backup plan")
    _row(channel, turn_id - 1, "assistant", "Snapshot nightly, restore quarterly.", settled=1)
    uid = _row(channel, turn_id, "user", "migrate the db")
    before = _compaction_markers()
    provider = _CompactionProvider()

    mp = _reader(channel, turn_id, uid, "migrate the db")
    with patch(_BUILD_CLIENT, return_value=provider):
        mp._recover_context(_limit(mp))
        drain_background_turns()

    assert _compaction_markers() == before + 1, (
        "a refusal with no calls to fold must dispatch the thread compactor"
    )
    assert provider.compaction_sends == 1
    assert provider.fold_bodies == [], (
        f"nothing to fold, yet a turn-compaction pass was sent: {provider.fold_bodies!r}"
    )
    assert mp.turn_compaction == ""
    assert mp.turn_compacted_call_id is None


def test_steps_to_fold_fold_the_turn_not_the_thread(db: sqlite3.Connection) -> None:
    """The cheaper fold first: calls the last fold left standing are the turn's.

    With a step to fold, the ladder folds the turn and leaves the thread's
    settled history exactly as it was — no compaction marker, no watermark. The
    summary goes onto the processor; the trail floor is set above the folded
    call, so the fold and its floor move together.
    """
    assert db is not None
    channel, turn_id = "web:ladder-steps-to-fold", 12
    uid = _row(channel, turn_id, "user", "migrate the db")
    prose = _row(channel, turn_id, "assistant", "ASSIST-ONE")
    call = _call(prose, "shell", "RESULT-ONE")
    before = _compaction_markers()
    provider = _CompactionProvider(fold_text="Ran the migration; next is the restore test.")

    mp = _reader(channel, turn_id, uid, "migrate the db")
    with patch(_BUILD_CLIENT, return_value=provider):
        mp._recover_context(_limit(mp))
        drain_background_turns()

    assert len(provider.fold_bodies) == 1, "the turn's steps were not folded"
    assert "RESULT-ONE" in provider.fold_bodies[0]
    assert _compaction_markers() == before, (
        "a turn with steps to fold must not also fold the thread"
    )
    assert mp.turn_compaction == "Ran the migration; next is the restore test."
    assert mp.turn_compacted_call_id == call, (
        "the fold must floor everything it folded, highest call id and all"
    )


def test_the_fold_writes_nothing_the_user_can_see(db: sqlite3.Connection) -> None:
    """No ``role='compaction'`` row, no extra ``tool_calls`` row: memory only.

    The fold replaces the turn's own steps, which the user never sees, so it
    leaves no trace in the transcript. The sub-processor runs on the compaction
    channel with ``skip_transcript`` and ``skip_input_row``, so it writes no
    transcript row at all.
    """
    assert db is not None
    channel, turn_id = "web:ladder-no-rows", 13
    uid = _row(channel, turn_id, "user", "migrate the db")
    prose = _row(channel, turn_id, "assistant", "ASSIST-ONE")
    _call(prose, "shell", "RESULT-ONE")
    rows_before = Transcript.filter("channel", channel).count()
    calls_before = _channel_calls(db, channel)
    provider = _CompactionProvider()

    mp = _reader(channel, turn_id, uid, "migrate the db")
    with patch(_BUILD_CLIENT, return_value=provider):
        mp._recover_context(_limit(mp))
        drain_background_turns()

    assert Transcript.filter("channel", channel).count() == rows_before, (
        "a turn compaction wrote rows into the visible transcript"
    )
    assert _channel_calls(db, channel) == calls_before, (
        "a turn compaction recorded a tool call the user could see"
    )
    assert db.execute(
        "SELECT COUNT(*) FROM transcript WHERE role = 'compaction'"
    ).fetchone()[0] == 0

def test_suppressed_history_turn_gets_no_ladder(db: sqlite3.Connection) -> None:
    """A one-shot processor has nothing to compact — the exception goes out.

    ``transcript_service.read()`` returns ``[]`` for a ``suppress_history``
    config, so any fold would re-send a byte-identical request; and the fold pass
    is itself such a processor, so letting it run would recurse with a fresh
    ``_context_limit_hits`` each time and the ladder's bound would never bind.
    """
    assert db is not None
    channel, turn_id = Channel.COMPACTION.value, 14
    uid = _row(channel, turn_id, "user", "compact this")
    prose = _row(channel, turn_id, "assistant", "ASSIST-ONE")
    _call(prose, "shell", "RESULT-ONE")
    before = _compaction_markers()
    provider = _CompactionProvider()

    mp = MessageProcessor(ThreadCompactionConfig(), raw_input="compact this")
    mp.channel = channel
    mp.turn_id = turn_id
    mp.uid = uid
    assert mp.config.suppress_history

    with pytest.raises(ContextLimit), patch(_BUILD_CLIENT, return_value=provider):
        mp._recover_context(_limit(mp))

    assert _compaction_markers() == before, "a suppressed-history turn has no recovery"
    assert provider.fold_bodies == []
    assert provider.compaction_sends == 0


def test_empty_fold_raises_instead_of_folding_blind(db: sqlite3.Connection) -> None:
    """Crash beats corrupt: an empty fold must not erase the turn's steps.

    The fold drops the calls it read out of the trail. If the pass answers with
    nothing, the turn is left holding neither the steps nor a summary of them —
    so it raises, ``_drive`` stamps the turn CRASHED, and nothing continues on a
    story that was never written."""
    assert db is not None
    channel, turn_id = "web:ladder-empty-fold", 15
    uid = _row(channel, turn_id, "user", "migrate the db")
    prose = _row(channel, turn_id, "assistant", "ASSIST-ONE")
    _call(prose, "shell", "RESULT-ONE")

    mp = _reader(channel, turn_id, uid, "migrate the db")
    with patch(_BUILD_CLIENT, return_value=_CompactionProvider(fold_text="   ")):
        with pytest.raises(TurnCompactionFailed):
            TurnCompactionService.capture(mp)
        drain_background_turns()

    assert mp.turn_compaction == "", "a failed fold must not touch the turn"
    assert mp.turn_compacted_call_id is None, "a failed fold must not raise the trail floor"


def _fold_body(mp: MessageProcessor) -> str:
    """The body the next fold would send — the layout and the floors, no model."""
    return TurnCompactionService._body(mp, TurnCompactionService.foldable_calls(mp))


def test_fold_body_layout_and_carry_forward(db: sqlite3.Connection) -> None:
    """The body is ``## Task`` / ``## Earlier summary`` / ``## Tool calls``.

    The earlier-summary section exists only when this turn has already folded
    once, and it carries that summary word for word — the chain runs through what
    the turn holds in memory, because no read reaches a fold that wrote no row.
    Each call is one line, ``[tool] params → result``, the result as the model
    was shown it, exactly as the act trail renders it.
    """
    assert db is not None
    channel, turn_id = "web:fold-body", 16
    uid = _row(channel, turn_id, "user", "migrate the db")
    prose = _row(channel, turn_id, "assistant", "ASSIST-ONE")
    _call(prose, "shell", "RESULT-ONE")
    _call(prose, "recall", "RESULT-TWO")

    mp = _reader(channel, turn_id, uid, "migrate the db")
    body = _fold_body(mp)
    assert body.startswith("## Task\nmigrate the db"), body
    assert "## Earlier summary" not in body, (
        f"a turn that has never folded was shown an earlier summary: {body!r}"
    )
    assert "## Tool calls\n[shell] {} → RESULT-ONE\n[recall] {} → RESULT-TWO" in body, body

    mp.turn_compaction = "FIRST-FOLD: I already ran the preflight checks."
    again = _fold_body(mp)
    assert "## Earlier summary\nFIRST-FOLD: I already ran the preflight checks." in again, again
    assert "## Tool calls" in again


def test_fold_body_floors_at_the_last_fold(db: sqlite3.Connection) -> None:
    """What an earlier fold already summarized is not folded again.

    Two floors, both the marker of a fold: the thread compactor's call in this
    exchange drops every call at or below it (that work is carried by the
    checkpoint), and ``mp.turn_compacted_call_id`` — the highest call of this
    turn's last fold — does the same for the turn's own summary. Without them the
    fold re-summarised a summary and the request grew with every compaction. An
    earlier exchange's calls never enter either way: ``by_exchange`` floors at
    this exchange's input row, as the act trail does."""
    assert db is not None
    channel, turn_id = "web:fold-floors", 17
    _row(channel, turn_id - 1, "user", "ASKED-FIRST-EXCHANGE")
    first_exchange_prose = _row(channel, turn_id - 1, "assistant", "PROSE-FIRST-EXCHANGE")
    _call(first_exchange_prose, "shell", "RESULT-FIRST-EXCHANGE")
    uid = _row(channel, turn_id, "user", "migrate the db")
    one = _row(channel, turn_id, "assistant", "ASSIST-ONE")
    _call(one, "shell", "RESULT-ONE")
    _call(one, ThreadCompaction.NAME, "COMPACTED-BOOKKEEPING")
    two = _row(channel, turn_id, "assistant", "ASSIST-TWO")
    _call(two, "shell", "RESULT-TWO")

    mp = _reader(channel, turn_id, uid, "migrate the db")
    body = _fold_body(mp)
    for kept in ("migrate the db", "RESULT-TWO"):
        assert kept in body, f"{kept!r} missing from the fold body: {body!r}"
    for dropped in ("RESULT-ONE", "COMPACTED-BOOKKEEPING", "RESULT-FIRST-EXCHANGE",
                    "ASKED-FIRST-EXCHANGE"):
        assert dropped not in body, (
            f"{dropped!r} predates a fold marker and was folded again: {body!r}"
        )

    # The floor is inclusive — the call sitting on it is the last one the fold
    # wrote over, which is where ``capture`` leaves ``turn_compacted_call_id``.
    mp.turn_compacted_call_id = max(
        cast("int", call.id) for call in TurnCompactionService.foldable_calls(mp)
    )
    after_turn_fold = _fold_body(mp)
    assert "RESULT-TWO" not in after_turn_fold, (
        f"a call the turn already folded rode into the next fold: {after_turn_fold!r}"
    )


def test_fold_task_is_the_newest_message_of_the_turn(db: sqlite3.Connection) -> None:
    """A turn steered mid-flight is working on the steer, not on what opened it.

    The message joined into a working turn is in its request every step (the act
    trail renders it) and is what the turn answers to from then on, so the fold's
    ``## Task`` is the newer of the two — by row id, the order ids are handed out
    in — and the older one does not ride along."""
    assert db is not None
    channel, turn_id = "web:fold-task", 18
    uid = _row(channel, turn_id, "user", "OPENED-THE-TURN")
    joined = _row(channel, turn_id, "user", "STEERED-MID-TURN")
    prose = _row(channel, turn_id, "assistant", "ASSIST-ONE")
    _call(prose, "shell", "RESULT-ONE")

    mp = _reader(channel, turn_id, uid, "OPENED-THE-TURN")
    assert "OPENED-THE-TURN" in _fold_body(mp)

    mp.consumed_joins = {uid: [cast("Transcript", Transcript.filter("id", joined).first())]}
    body = _fold_body(mp)
    assert "## Task\nSTEERED-MID-TURN" in body, body
    assert "OPENED-THE-TURN" not in body, (
        f"the superseded input still led the fold: {body!r}"
    )


def test_work_so_far_renders_only_once_there_is_a_fold() -> None:
    """The turn's prompt carries ``## Work so far`` around the summary — or nothing.

    Delivery is the prompt slot: the summary lives in memory, so no read of the
    transcript can ever bring it back. Both the user and the schedule builder
    carry it, and a turn with no fold carries neither the heading nor the
    continuity line."""
    summary = "I ran the preflight and the migration; next is the restore test."
    for config, expect in ((UserConfig(), "user:"), (ScheduledConfig(), "Scheduled task:")):
        mp = MessageProcessor(config, raw_input="migrate the db", turn_id=1)
        bare = mp.prompt_service.user_prompt()
        assert "## Work so far" not in bare, (
            f"a turn with no fold was shown its frame: {bare!r}"
        )

        mp.turn_compaction = summary
        prompt = mp.prompt_service.user_prompt()
        assert f"## Work so far\n{summary}" in prompt, (
            f"the fold never reached the prompt: {prompt!r}"
        )
        assert (
            "Work so far holds the results of the steps you already performed on the "
            "current task. Continue working to complete the task; don't redo finished work."
        ) in prompt, f"the fold rendered outside its frame: {prompt!r}"
        assert expect in prompt, f"this was not the {expect} builder"


def test_a_folded_call_leaves_the_trail_with_its_prose_and_thinking(
    db: sqlite3.Connection,
) -> None:
    """The floor hides the folded step whole: call, interim prose, thinking trace.

    The summary replaces the step, so the trail must stop showing any part of it
    — the call line, the ``[interim_response]`` written beside it, and the
    thinking trace anchored to its row. The thread compactor's marker floors the
    trail the same way; this is the turn fold doing it from memory, with no row
    of its own to floor anything by."""
    assert db is not None
    channel, turn_id = "web:trail-floor", 19
    uid = _row(channel, turn_id, "user", "migrate the db")
    _call(uid, "recall", "[recall]\nSEED-MEMORY", params='{"query": "migrate the db", "_auto": true}')
    folded_row = _row(channel, turn_id, "assistant", "PROSE-OF-FOLDED-STEP")
    folded_call = _call(folded_row, "shell", "RESULT-OF-FOLDED-STEP")
    TranscriptThinking.insert(folded_row, "THINKING-OF-FOLDED-STEP", 0, 0)
    kept_row = _row(channel, turn_id, "assistant", "PROSE-OF-LIVE-STEP")
    _call(kept_row, "shell", "RESULT-OF-LIVE-STEP")

    mp = _reader(channel, turn_id, uid, "migrate the db")
    trail = mp.prompt_service.act_trail()
    for present in ("RESULT-OF-FOLDED-STEP", "PROSE-OF-FOLDED-STEP", "THINKING-OF-FOLDED-STEP"):
        assert present in trail, f"{present!r} should still show before any fold: {trail!r}"

    mp.turn_compaction = "Ran the migration step; next is the restore test."
    mp.turn_compacted_call_id = folded_call
    folded_trail = mp.prompt_service.act_trail()
    for gone in ("RESULT-OF-FOLDED-STEP", "PROSE-OF-FOLDED-STEP", "THINKING-OF-FOLDED-STEP"):
        assert gone not in folded_trail, (
            f"{gone!r} belonged to a folded step and still rendered: {folded_trail!r}"
        )
    assert "RESULT-OF-LIVE-STEP" in folded_trail, (
        f"a fold must not drop the steps after it: {folded_trail!r}"
    )
    assert "SEED-MEMORY" in folded_trail, (
        f"a turn fold must leave the turn's recall beside the summary: {folded_trail!r}"
    )

    # A thread fold folds settled history, never the exchange in flight, so its
    # marker takes the folded step and the live one with it but leaves the
    # turn's own recall: the re-sent step still answers with its memory.
    _call(_row(channel, turn_id, "assistant", ""), ThreadCompaction.NAME, "Thread compacted.")
    thread_folded_trail = mp.prompt_service.act_trail()
    assert "RESULT-OF-LIVE-STEP" not in thread_folded_trail, (
        f"a thread fold's marker must floor the calls below it: {thread_folded_trail!r}"
    )
    assert "SEED-MEMORY" in thread_folded_trail, (
        f"a thread fold must leave the turn's recall in place: {thread_folded_trail!r}"
    )
