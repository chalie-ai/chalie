# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""Feature test: the per-config ``max_steps`` hard cap.

A turn past its config's ``max_steps`` is crashed, never silently truncated:
``MessageProcessor._step`` counts each recursing step and raises before the
over-cap step stores a row or dispatches a call, so ``_drive`` stamps the
``turn_execution`` CRASHED with a reason naming the cap. Every scripted step
varies its parameters and prose, so the identical-call runaway guard cannot be
what ends the turn.

Real ``MessageProcessor`` turns run against the migrated SQLite DB; the only
substitution is the LLM transport (``provider_service.build_client``), swapped
for a scripted client replaying one response per step. The tool each step calls
is unregistered on purpose: dispatch answers it as unknown, with no side effect,
yet still writes its ``tool_calls`` row, so "did this call run?" is a database
fact.
"""

import copy
import sqlite3
from collections.abc import Iterator

import pytest

import services.provider_service as provider_service
from configs.channels.user import UserConfig
from controllers.message_processor import MessageProcessor
from exceptions import StepCapExceeded
from models.provider_response import ProviderResponse
from models.tool_call import ToolCall
from models.transcript import Transcript
from models.turn_execution import TurnExecution
from services.provider_api import ProviderApiRequest
from tests.helpers import drain_background_turns

pytestmark = [pytest.mark.unit, pytest.mark.usefixtures("chat_provider")]

#: The tool every step calls (see the module docstring for why it is unregistered).
_TOOL = "noop_probe"


def _probe(step: int) -> dict[str, object]:
    """One provider-shaped ``noop_probe`` call, its single parameter keyed on
    *step* — so no two steps share a call, which is precisely what the
    identical-call runaway guard counts."""
    return {"id": f"tc{step}", "name": _TOOL, "input": {"q": f"probe-{step}"}}


def _probe_step(step: int) -> ProviderResponse:
    """A model step that calls the probe and says different prose while doing
    it. Non-empty, mutually distinct text also keeps the guard's response-text
    tally out of the way, and keeps this out of the empty-completion steer."""
    return ProviderResponse(
        text=f"Checking probe {step}.",
        model="scripted",
        tool_calls=[_probe(step)],
    )


def _answer(text: str) -> ProviderResponse:
    """A model step that calls nothing and answers — the shape that settles."""
    return ProviderResponse(text=text, model="scripted", tool_calls=None)


def _config(max_steps: int | None) -> UserConfig:
    """The production user config with the step cap pinned to *max_steps*, by the
    frozen-clone idiom ``ProcessorConfig.with_hidden_input`` uses."""
    clone = copy.copy(UserConfig())
    object.__setattr__(clone, "max_steps", max_steps)
    return clone


class _ScriptedProvider:
    """Replays one scripted ``ProviderResponse`` per ``send()`` call, in order.

    Past the end of the script it returns a benign terminal (no-tool, empty)
    response rather than raising: a COMPLETED ``user`` turn spawns a
    fire-and-forget thread-label turn (``_maybe_fire_gist``) that makes its own
    provider call on a daemon thread this test does not script for. The
    tolerance cannot mask a cap that failed to fire — the terminal answer calls
    no tool, so an uncapped turn ends COMPLETED, which is exactly what the crash
    test asserts against."""

    _TERMINAL = ProviderResponse(text="", model="scripted-overflow", tool_calls=None)

    def __init__(self) -> None:
        self._queue: list[ProviderResponse] = []

    def script(self, *responses: ProviderResponse) -> None:
        """Queue the answers the following ``send()`` calls return, in order."""
        self._queue.extend(responses)

    def get_context_limit(self) -> int:
        return 200000

    def send(self, dto: ProviderApiRequest) -> ProviderResponse:
        return self._queue.pop(0) if self._queue else self._TERMINAL


@pytest.fixture
def provider(
    chat_provider: sqlite3.Connection, monkeypatch: pytest.MonkeyPatch,
) -> Iterator[_ScriptedProvider]:
    """Install the scripted client at the one network seam, on top of the real
    provider row ``chat_provider`` registers, and drain afterwards the daemon
    turns a settled turn spawns so nothing leaks into the next test."""
    double = _ScriptedProvider()
    monkeypatch.setattr(provider_service, "build_client", lambda *_a, **_k: double)
    yield double
    drain_background_turns()


def _run(provider: _ScriptedProvider, max_steps: int | None, raw_input: str) -> MessageProcessor:
    """Drive a real user turn on a config capped at *max_steps* to termination —
    the same two calls ``MessageProcessor.process()`` makes."""
    mp = MessageProcessor(_config(max_steps), raw_input=raw_input)  # inert (I2)
    mp.begin()
    mp.result()
    return mp


def _probe_calls(mp: MessageProcessor) -> list[ToolCall]:
    """This turn's dispatched ``noop_probe`` rows, oldest-first: the DB record of
    which calls the loop actually ran. Filtered by name because a fresh user turn
    carries one other call row — the turn-0 memory seed's ``recall``, dispatched
    outside ``_step`` and so never counted against the cap."""
    return [c for c in mp.tool_call_service.by_turn() if c.tool_name == _TOOL]


def _settled_answers(mp: MessageProcessor) -> list[dict[str, object]]:
    """The settled assistant rows of this turn — the answer(s) it gave. The
    interim rows a tool step writes are stored UNSETTLED so that step's calls can
    anchor to them, so a turn that never answered has none of these."""
    return [
        row for row in Transcript.by_turn(mp.channel, mp.turn_id)
        if row["role"] == "assistant" and row["settled"]
    ]


# ── tests ─────────────────────────────────────────────────────────────────────

def test_a_turn_over_its_cap_is_stamped_crashed_naming_the_cap(
    db: sqlite3.Connection, provider: _ScriptedProvider,
) -> None:
    """A capped turn that keeps working is crashed, not silently truncated. The
    model calls the probe on each of three steps — different parameters every
    time, different prose every time, so the identical-call runaway guard cannot
    fire — against a config capped at two. The third step is counted and then
    refused before it stores anything or runs its call, and the turn's execution
    row carries the cap in its reason."""
    assert db is not None  # fixture is taken for its binding side effect (real DB gateway)
    provider.script(_probe_step(1), _probe_step(2), _probe_step(3))

    mp = _run(provider, 2, "keep probing until you have it")

    execution = mp.turn_execution_service.latest_for_turn()
    assert execution is not None
    assert execution.state == TurnExecution.CRASHED
    assert isinstance(mp.crash_exception, StepCapExceeded)
    assert execution.stop_reason is not None
    assert "max_steps=2" in execution.stop_reason
    # Not the runaway guard firing under another name: nothing repeated, and the
    # reason is the step-count message, not the repeated-call one.
    assert "identical parameters" not in execution.stop_reason
    # Steps 1 and 2 ran; step 3 never got past being counted — the cap is read
    # after the step exists and before its calls are dispatched.
    assert len(_probe_calls(mp)) == 2
    # And a crashed turn never settles an answer, though the two kept steps left
    # their unsettled interim rows behind.
    assert _settled_answers(mp) == []


def test_the_same_script_under_no_cap_answers_normally(
    db: sqlite3.Connection, provider: _ScriptedProvider,
) -> None:
    """The control that makes the crash above mean the cap. The same three probe
    steps — one more than the capped turn was allowed — and then an answer,
    against an uncapped config (the conversational default): the loop is free to
    recurse, all three calls are recorded, the turn COMPLETES with no crash
    reason, and one answer settles."""
    assert db is not None  # fixture is taken for its binding side effect (real DB gateway)
    provider.script(_probe_step(1), _probe_step(2), _probe_step(3), _answer("Probing done — all three checked."))

    mp = _run(provider, None, "keep probing until you have it")

    execution = mp.turn_execution_service.latest_for_turn()
    assert execution is not None
    assert execution.state == TurnExecution.COMPLETED
    assert "max_steps" not in (execution.stop_reason or "")
    assert len(_probe_calls(mp)) == 3
    answers = _settled_answers(mp)
    assert len(answers) == 1
    assert "Probing done" in str(answers[0]["content"])
