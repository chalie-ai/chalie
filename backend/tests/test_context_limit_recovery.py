"""Feature test: ``ContextLimit`` — the compact-then-continue recovery loop.

The exception is raised by ONE event: **mid-inference**, when the provider
itself rejects the payload for length and the thin client raises. An answer the
provider actually served is kept whatever occupancy it reports — nothing here is
thrown away for being full — and the turn's own between-step checks (the
occupancy point and the growth check in ``MessageProcessor._track_growth``)
compact *before* a send instead of discarding one after it.

Either way the turn compacts its history and re-enters the step loop, so the
retry is a *smaller* request rather than the same one sent twice.

Nothing in this path estimates anything. The only number ever read is the one the
provider itself reported for the request in hand, which ``ProviderService`` also
writes to the ledger.

Drives the real production entry point (construct inertly, ``begin()``,
``result()``) against the real, fully-migrated SQLite DB, with the real
``ProviderService``, ``MessageProcessor`` step loop, dispatcher and
``TurnExecution`` state machine all running. The only substitution is the LLM
network boundary — ``services.provider_service.build_client`` (the same seam
``test_context_size_signal.py`` uses) — because the whole point is to script
what the provider says about size.

Three claims, one per branch the recovery actually carries:

1. a provider that rejects the payload mid-inference compacts and retries — the
   client raises without a turn attached, and ``ProviderService`` attaches its
   own before it reaches the handler;
2. a payload that will never fit is let out after a bounded number of attempts
   instead of recursing forever;
3. the window every one of the above is measured against comes from
   ``providers.context_window`` and nowhere else — ``pin_context_window`` reads
   the column, probes and persists it once when unset, clamps it to 200k, and
   raises rather than substituting a default when it cannot be determined.
"""

import sqlite3
from typing import cast
from unittest.mock import patch

import pytest

from abilities.thread_compaction import ThreadCompaction
from configs.channels.user import UserConfig
from controllers.message_processor import MessageProcessor
from exceptions import ContextLimit, ProviderError
from models.provider import Provider as ProviderModel
from models.provider_response import ProviderResponse
from models.tool_call import ToolCall
from models.turn_execution import TurnExecution
from services.database import Database
from services.provider_api import MAX_CONTEXT_WINDOW
from services.provider_db_service import ProviderDbService
from tests.helpers import drain_background_turns

pytestmark = [pytest.mark.unit, pytest.mark.usefixtures("chat_provider")]

_BUILD_CLIENT = "services.provider_service.build_client"

# Deliberately below MAX_CONTEXT_WINDOW so an asserted window can only have come
# from the source under test, never from a silently-substituted ceiling.
_CLIENT_WINDOW = 120_000
#: Far below the 90% occupancy point at which a turn compacts between its steps
#: (90% of _CLIENT_WINDOW is 108_000): a report this size is never what made the
#: turn compact, so on the tests that use it the refusal DURING the send is
#: provably the only thing that could have fired.
_UNDER_CAP = 1_000


class _ReportingProvider:
    """A real functional double at the network boundary: implements the thin
    client protocol and scripts what the provider *reports* about the request it
    just served.

    ``send`` answers with a ``tokens_input`` drawn from ``reports`` — one entry
    per call, the last repeating. That number is the provider's own count of the
    request it just served, and it is the ONLY size signal anywhere in this path:
    ``ProviderService`` writes it to the ledger and hands the answer back with it;
    the MessageProcessor is the layer that weighs it, between steps. Nothing
    measures the outgoing payload, here or in production.

    ``raise_on_send`` is the refusal itself — a provider that accepts the request
    and only then rejects it for length, exactly as a real 413 /
    ``context_length_exceeded`` arrives, and the ONLY way this exception is
    raised on a send."""

    def __init__(
        self, reports: list[int], raise_on_send: int = 0, cached: int = 0,
    ) -> None:
        self._reports = reports
        self._raise_on_send = raise_on_send
        self._cached = cached
        self.sends = 0

    def get_context_limit(self) -> int:
        return _CLIENT_WINDOW

    def send(self, _dto: object) -> ProviderResponse:
        self.sends += 1
        if self.sends <= self._raise_on_send:
            # No MessageProcessor: a client has no turn. ProviderService is the
            # layer that knows whose turn it was and must attach it.
            raise ContextLimit("payload exceeds the model's maximum context length")
        return ProviderResponse(
            text="answered after making room",
            model="scripted-context-limit",
            tool_calls=None,
            tokens_input=self._reports[min(self.sends - 1, len(self._reports) - 1)],
            # Disjoint from tokens_input, exactly as the real providers report
            # it: a cached token is counted HERE and not there.
            tokens_cache_read=self._cached or None,
        )


def _terminal_state(mp: MessageProcessor) -> str:
    """The turn's stamped terminal state, read back off the real row — the same
    record the UI and the crash toast are driven from."""
    execution = mp.turn_execution_service.latest_for_turn()
    assert execution is not None, "the turn never stamped an execution row"
    return execution.state


def _run(provider: _ReportingProvider, raw_input: str) -> MessageProcessor:
    """Drive a real user turn to termination against *provider*, then quiesce any
    post-turn daemon turns inside the patch so the test stays hermetic."""
    mp = MessageProcessor(UserConfig(), raw_input=raw_input)  # inert (I2)
    with patch(_BUILD_CLIENT, return_value=provider):
        mp.begin()
        mp.result()
        drain_background_turns()
    return mp


def test_provider_side_rejection_takes_the_same_recovery(db: sqlite3.Connection) -> None:
    """A provider that accepts the request and only then rejects it for length
    lands on the same compact-then-continue path.

    The client raises with no turn attached (it has none); ``ProviderService``
    attaches its own before re-raising, which is the only reason the handler can
    reach a MessageProcessor to compact. Every report on the turn is well under
    any safe window, so nothing the provider ANSWERED could have fired — the
    refusal during the send is."""
    assert db is not None
    provider = _ReportingProvider(reports=[_UNDER_CAP], raise_on_send=1)

    mp = _run(provider, "a request the provider refuses for length")

    assert provider.sends >= 2, "the rejected request was never retried"
    assert _terminal_state(mp) == TurnExecution.COMPLETED
    # The turn hit the wall at step 0 — no tool call of its own to fold — so the
    # ladder's third rung is the one that runs: the thread compactor is dispatched
    # and the retry is a smaller request.
    assert ToolCall.filter("tool_name", ThreadCompaction.NAME).count() >= 1, (
        "a refusal with no steps to fold must fold the thread"
    )
    assert mp.turn_compaction == "", "a step-0 refusal never folds the turn"


def test_unfittable_payload_is_let_out_not_spun_on(db: sqlite3.Connection) -> None:
    """A payload the provider rejects however often it is compacted crashes the
    turn loudly instead of recursing forever.

    Compaction is the only lever the handler has, so a rejection that survives it
    will survive the next one too — a window smaller than the prompt itself, or
    one oversized turn. The bound is what makes that a CRASHED turn (visible,
    with a reason) rather than a thread spinning until the process dies.

    Driven through the provider-side rejection because that is the branch that
    repeats: every compaction is followed by a send the provider refuses again,
    and the bound is what ends the loop instead of letting it spin."""
    assert db is not None
    provider = _ReportingProvider(reports=[_UNDER_CAP], raise_on_send=99)  # never accepted

    mp = _run(provider, "a prompt that cannot be made to fit")

    assert _terminal_state(mp) == TurnExecution.CRASHED
    # Bounded, not infinite: a handful of attempts, not thousands.
    assert provider.sends < 10, f"recovery was not bounded — {provider.sends} attempts"


#: An official-OpenAI config needs no host and no network to be probed — the
#: published table answers directly — which makes it the honest vehicle for
#: exercising pin_context_window's real code path with nothing stubbed out.
def _openai_config(**overrides: object) -> dict[str, object]:
    return {
        "platform": "openai", "model": "gpt-4o", "api_key": "k", **overrides,
    }


def test_pin_context_window_prefers_the_column_and_clamps_it() -> None:
    """A row that carries a window answers from the column, hard-capped at 200k.

    The clamp is applied on the way out as well as on the way in, so a row that
    predates the ceiling (or was written by hand) still cannot lift the cap."""
    service = ProviderDbService()

    assert service.pin_context_window(_openai_config(context_window=64_000)) == 64_000
    assert service.pin_context_window(
        _openai_config(context_window=5_000_000)
    ) == MAX_CONTEXT_WINDOW


@pytest.mark.parametrize("unpinned", [{}, {"context_window": None}, {"context_window": 0}])
def test_pin_context_window_probes_an_unpinned_row_and_stamps_it(
    unpinned: dict[str, object],
) -> None:
    """Missing, NULL and 0 all mean *unpinned* — none of them is a window.

    The probed answer is written back onto the config it was handed, which is
    what stops a single turn probing twice for the same provider."""
    config = _openai_config(**unpinned)

    assert ProviderDbService().pin_context_window(config) == 128_000
    assert config["context_window"] == 128_000


def test_pin_context_window_persists_so_the_row_converges(db: sqlite3.Connection) -> None:
    """The probe is a one-off: it lands in the column, not just the return value.

    ``ProviderService.send`` builds a fresh client per call, so a client's own
    probe cache dies with it — without the write-back every send would re-probe
    the host forever."""
    assert db is not None
    with Database.transaction():
        row = ProviderModel(
            name="pin-convergence", platform="openai", model="gpt-4o",
            host=None, api_key=None, dimensions=None, timeout=120,
            supports_vision=0, context_window=None,
        ).save()
    provider_id = cast(int, row.id)
    service = ProviderDbService()

    assert service.pin_context_window(_openai_config(id=provider_id)) == 128_000

    stored = service.get_provider_by_id(provider_id) or {}
    assert stored["context_window"] == 128_000, "the probe must converge the row"


def test_pin_context_window_raises_when_the_host_cannot_be_reached() -> None:
    """An unreachable provider is a loud failure, never a default.

    This is now the only case that raises, and the distinction is deliberate: a
    host that answers — even to refuse — is sized, so the fault it reported
    surfaces at send time where the message names it. A host that answers
    nothing leaves the window genuinely unknown, and inventing one here would
    silently mis-size compaction for as long as the row survives.

    Port 1 is closed, so this resolves without touching the network. Asserting
    the raise through an unknown *model* instead would have leaned on
    api.openai.com answering, and passed offline for the wrong reason."""
    with pytest.raises(ProviderError):
        ProviderDbService().pin_context_window(
            _openai_config(model="not-a-real-model", host="http://127.0.0.1:1/v1"),
        )
