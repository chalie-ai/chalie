"""Feature test: a cancel that lands while the provider call is in flight must
end the turn without persisting what that call produced.

Two shapes of "in flight" are covered. A provider call carries no timeout, so
one that never answers is ended by its own watcher, which aborts the call once
the turn is stopped (``ProviderService._abort_on_stop``) — the last test runs
the real OpenAI-compatible client, over http and https, against a local
endpoint that never replies. A call whose answer comes back before that abort
lands is caught by the checkpoint right after ``_send_with_retry`` returns and
before the response is stored. Before that checkpoint existed, the single-shot
(no-tool-calls) branch called ``self._store(response.text)`` unconditionally,
so a turn cancelled while the model was still generating still persisted and
rendered the full answer.

Drives the real production entry point (construct inertly, ``begin()``,
``result()`` — exactly what ``MessageProcessor.process()`` does) against the
real, fully-migrated SQLite database, with the real ``TurnExecutionService``
and ``TranscriptService`` doing every read/write. The only substitution is the
LLM network boundary: ``ProviderService`` builds its thin transport client via
``services.llm_clients.factory.build_client`` (mirrors the existing pattern in
``test_message_markdown_to_html.py``); the checkpoint tests' fake client calls
the real ``TurnExecutionService.cancel()`` — the exact chokepoint both
``DELETE /api/threads/<turn_id>`` and a turn's own self-cancel ability route
through — before returning its response. That reproduces "the DELETE lands
while the call is in flight" without touching any internal flag directly.
"""

import socket
import sqlite3
import threading
from unittest.mock import patch

import pytest

from configs.channels.user import UserConfig
from controllers.message_processor import MessageProcessor
from models.provider_response import ProviderResponse
from models.transcript import Transcript
from models.turn_execution import TurnExecution
from services.llm_clients.openai_compatible import OpenAICompatibleClient
from tests.helpers import drain_background_turns

pytestmark = [pytest.mark.unit, pytest.mark.usefixtures("chat_provider")]

# ProviderService builds its thin transport client via this factory call — the
# real network boundary (see test_message_markdown_to_html.py for precedent).
_BUILD_CLIENT = "services.provider_service.build_client"


class _RecordingProvider:
    """Returns one fixed, terminal response and no tool calls."""

    def __init__(self, response_text: str) -> None:
        self._response_text = response_text

    def get_context_limit(self) -> int:
        return 200000


    def send(self, _dto: object) -> ProviderResponse:
        return ProviderResponse(text=self._response_text, model="recorder", tool_calls=None)


class _CancellingProvider(_RecordingProvider):
    """Same as ``_RecordingProvider``, but simulates a cancel request landing
    while this "network call" is in flight: it flips ``cancel_requested`` via
    the real ``TurnExecutionService.cancel()`` chokepoint before returning the
    response — the model still finished generating a full answer, but the
    turn was asked to stop before that answer came back."""

    def __init__(self, mp: MessageProcessor, response_text: str) -> None:
        super().__init__(response_text)
        self._mp = mp

    def send(self, dto: object) -> ProviderResponse:
        cancelled = self._mp.turn_execution_service.cancel()
        assert cancelled is not None  # sanity: the real cancel write succeeded
        return super().send(dto)


def _tool_step(text: str, probe: str) -> ProviderResponse:
    """A provider call that dispatches one (unknown-ability, so inert) tool call."""
    return ProviderResponse(
        text=text, model="recorder",
        tool_calls=[{"name": "noop_probe", "input": {"q": probe}}],
    )


class _CancelOnToolCallProvider(_RecordingProvider):
    """Cancel lands while the provider call is in flight, and the call that
    comes back made tool calls (no prose) — a call whose row would be an empty
    step row, were it stored."""

    def __init__(self, mp: MessageProcessor) -> None:
        super().__init__("")
        self._mp = mp

    def send(self, _dto: object) -> ProviderResponse:
        self._mp.turn_execution_service.cancel()
        return _tool_step("", "never dispatched")


class _HungEndpoint:
    """A provider endpoint that takes one connection and never answers: it reads
    what the client sends first — the request head, or with ``handshake`` just
    the opening of a TLS handshake it never replies to — reports that it
    arrived, then holds the connection until the client lets go of it. It stops
    listening after the first connection, so a resend would be refused rather
    than served."""

    def __init__(self, *, handshake: bool) -> None:
        self._listener = socket.create_server(("127.0.0.1", 0))
        self.port: int = self._listener.getsockname()[1]
        self._handshake = handshake
        self.first_bytes = b""
        self.arrived = threading.Event()
        self.released = threading.Event()
        threading.Thread(target=self._serve, name="hung-endpoint", daemon=True).start()

    def _serve(self) -> None:
        conn, _ = self._listener.accept()
        self._listener.close()
        with conn:
            head = b""
            while chunk := conn.recv(65536):
                head += chunk
                if self._handshake or b"\r\n\r\n" in head:
                    break
            self.first_bytes = head
            self.arrived.set()
            try:
                while conn.recv(65536):
                    pass
            except ConnectionResetError:
                pass  # a reset is the client letting go too
            self.released.set()


def test_cancel_observed_after_provider_returns_discards_response_and_ends_cancelled(
    db: sqlite3.Connection,
) -> None:
    """A cancel that lands while the provider call is in flight, on a
    single-shot (no-tool-calls) turn, must discard the returned essay: zero
    assistant transcript rows for this turn, and the execution row ends
    CANCELLED rather than COMPLETED."""
    assert db is not None  # fixture is taken for its binding side effect (real DB gateway)
    mp = MessageProcessor(UserConfig(), raw_input="write me a short essay")  # inert (I2)
    provider = _CancellingProvider(mp, "Here is the full essay the model produced.")

    with patch(_BUILD_CLIENT, return_value=provider):
        mp.begin()
        mp.result()

    rows = Transcript.by_turn(mp.channel, mp.turn_id)
    assistant_rows = [r for r in rows if r["role"] == "assistant"]
    assert assistant_rows == []  # the essay was discarded, never persisted

    execution = mp.turn_execution_service.latest_for_turn()
    assert execution is not None
    assert execution.ended_at is not None
    assert execution.state == TurnExecution.CANCELLED
    assert bool(execution.cancel_requested) is True


def test_uncancelled_turn_persists_the_same_response(db: sqlite3.Connection) -> None:
    """Contrast case, same essay, same single-shot shape, no cancel: this
    proves the checkpoint — not some unrelated no-op — is what makes the
    difference above. Without a cancel request the response IS persisted and
    the execution row ends COMPLETED."""
    assert db is not None  # fixture is taken for its binding side effect (real DB gateway)
    mp = MessageProcessor(UserConfig(), raw_input="write me a short essay")  # inert (I2)
    provider = _RecordingProvider("Here is the full essay the model produced.")

    with patch(_BUILD_CLIENT, return_value=provider):
        mp.begin()
        result = mp.result()
        # The finished turn names its thread in the background; let that call
        # end on this double, not on the next test's database.
        drain_background_turns()

    assert result == "Here is the full essay the model produced."
    rows = Transcript.by_turn(mp.channel, mp.turn_id)
    assistant_rows = [r for r in rows if r["role"] == "assistant"]
    assert len(assistant_rows) == 1
    assert assistant_rows[0]["content"] == "Here is the full essay the model produced."

    execution = mp.turn_execution_service.latest_for_turn()
    assert execution is not None
    assert execution.ended_at is not None
    assert execution.state == TurnExecution.COMPLETED
    assert bool(execution.cancel_requested) is False


def test_cancel_before_a_tool_call_is_stored_leaves_no_row_and_hides_the_turn(
    db: sqlite3.Connection,
) -> None:
    """The other side of the same rule: a cancel that lands while a tool-only
    call is still in flight is observed before that call's row exists, so no
    assistant row is written for it, its tool call never dispatches, the turn
    ends CANCELLED — and with nothing but the user's own input left, the turn
    is hidden from the thread feed exactly like any cancelled orphan."""
    assert db is not None  # fixture is taken for its binding side effect (real DB gateway)
    mp = MessageProcessor(UserConfig(), raw_input="look into both things")  # inert (I2)

    with patch(_BUILD_CLIENT, return_value=_CancelOnToolCallProvider(mp)):
        mp.begin()
        mp.result()

    execution = mp.turn_execution_service.latest_for_turn()
    assert execution is not None
    assert execution.state == TurnExecution.CANCELLED
    rows = Transcript.by_turn(mp.channel, mp.turn_id)
    assert [r for r in rows if r["role"] == "assistant"] == []
    assert [c for c in mp.tool_call_service.by_turn() if c.tool_name == "noop_probe"] == []
    assert Transcript.recent_threads(mp.channel) == []
    assert Transcript.count_turns(mp.channel) == 0


@pytest.mark.parametrize(("scheme", "opening"), [
    ("http", b"POST /v1/chat/completions HTTP/1.1\r\n"),
    ("https", b"\x16"),  # a TLS handshake record: the call is stuck before any request
])
def test_stop_ends_a_provider_call_that_never_answers(
    db: sqlite3.Connection, scheme: str, opening: bytes,
) -> None:
    """A provider call carries no timeout, so a provider that takes the request
    and never replies would hold the turn forever if Stop could not reach the
    call itself. The real OpenAI-compatible client sends to an endpoint that
    never answers — over https it never even answers the TLS handshake, where
    the client is still on a plain socket. Once the client's first bytes have
    arrived, the turn is stopped through the same chokepoint
    DELETE /api/threads/<turn_id> uses. The call's watcher must let go of the
    connection, the turn must end CANCELLED, nothing is stored, and the call is
    not made a second time."""
    assert db is not None  # fixture is taken for its binding side effect (real DB gateway)
    endpoint = _HungEndpoint(handshake=scheme == "https")
    client = OpenAICompatibleClient({
        "platform": "openai_compatible",
        "model": "hung-model",
        "host": f"{scheme}://127.0.0.1:{endpoint.port}/v1",
        "api_key": "test-no-auth",
    })
    mp = MessageProcessor(UserConfig(), raw_input="write me a short essay")  # inert (I2)

    with patch(_BUILD_CLIENT, return_value=client):
        mp.begin()
        endpoint.arrived.wait()
        assert mp.turn_execution_service.cancel() is not None
        mp.result()

    endpoint.released.wait()
    assert endpoint.first_bytes.startswith(opening)
    execution = mp.turn_execution_service.latest_for_turn()
    assert execution is not None
    assert execution.state == TurnExecution.CANCELLED
    assert [r for r in Transcript.by_turn(mp.channel, mp.turn_id) if r["role"] == "assistant"] == []
