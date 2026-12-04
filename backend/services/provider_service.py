"""ProviderService — the provider-communication coordinating service (§4.2).

Resolves the per-turn provider selection, builds and holds the thin transport
client, and sends one :class:`~models.provider_request.ProviderRequest`
through the cap chokepoint, then logs the call. It is a send-and-check layer:
it decides NOTHING about the turn — no withholding a request before it goes
out, no exemptions of its own, no reading of what an earlier call cost. It
sends, and it checks the answer the engine gave to the request in hand:

* the provider refused the payload for length — the thin client raises
  ``ContextLimit`` and this layer attaches the turn to it;
* the call succeeded but came back reporting more of the window than the
  MessageProcessor's ``safe_window`` allows — the response is thrown away and
  the same ``ContextLimit`` is raised, because the turn must not keep building
  on a context that has no room left in it.

Either is the MessageProcessor's cue to compact-then-retry; any other provider
failure bubbles straight up for the MP's own resend policy to catch (§6.4). The
fraction a response is checked against arrives with the send as the MP's
``safe_window``; it is never decided here.

Nothing here measures, estimates or tokenises the outgoing request, and nothing
is read back out of ``llm_call_log``. The only size signal is the one the
provider itself reported for the request it just served (see
``ProviderResponse.context_tokens``), and a provider that reports no count is
checked against nothing.

The two transient notices this layer DOES own — neither a turn state, both
emitted through ``mp.push_websocket``, which is their only broadcast gate — are
``provider_retry`` (a toast raised while the MP's retry loop is still in flight)
and ``context_usage`` (how full each CHAT request was against its window). Both
belong here because this layer already holds both halves of that fraction: the
window it enforces against, and the count the provider reported.

Owns the thin ``llm_clients/*`` (constructed and held here; transport-only,
no ``mp``) and the per-turn provider *selection* reads (main/vision/delegate
resolution). Admin provider-config write CRUD stays off-spine — leaf admin
(``services/provider_db_service.py``, ``services/provider_cache_service.py``)
is read-only reached from here, unmodified.
"""

from __future__ import annotations

import logging
import re
import threading
from dataclasses import asdict
from typing import TYPE_CHECKING, cast

from configs.enums.provider_type import ProviderType
from exceptions import ContextLimit, ProviderError
from models.provider_response import ProviderResponse
from models.turn_signal import TurnSignal
from services.llm_clients.factory import build_client

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor
    from models.provider_request import ProviderRequest
    from contracts.provider_client import ProviderClient
    from services.provider_api import ProviderApiRequest

# Leaked provider sentinel tokens (``<|...|>``) stripped from tool args.
_LLM_SENTINEL_PATTERNS = (
    re.compile(r'<\|[^|<>]*\|>'),
    re.compile(r'<\|[^|<>]*\|'),
)

# How often an in-flight call re-reads whether its turn was stopped. A polling
# cadence, not a deadline: the call itself runs as long as the provider takes.
_STOP_POLL_S = 1.0

#: What part of the window the answer to a send may occupy, for a sender that did not
#: say otherwise. The MessageProcessor owns this number and passes it with every send;
#: the service only enforces the fraction it is handed, and this is the fallback. A
#: one-shot send is handed 1.0 instead: the whole window may be used.
DEFAULT_SAFE_WINDOW = 0.9

logger = logging.getLogger(__name__)


def _window_of(config: dict[str, object], client: ProviderClient | None = None) -> int:
    """The context window for ``config`` — always ``providers.context_window``.

    A thin pass-through to :meth:`ProviderDbService.pin_context_window`, which
    self-heals the column (probe once, clamp, persist) and raises when the
    window cannot be determined. There is deliberately no fallback here: this
    layer is a reader of that column, never a second opinion on it. ``client``,
    when given, is the one a probe asks.
    """
    from services.provider_db_service import ProviderDbService  # noqa: PLC0415

    return ProviderDbService().pin_context_window(config, client)


class ProviderService:
    """Sends provider requests, resolves selection/limits, sanitises tool args."""

    def __init__(self, mp: MessageProcessor) -> None:
        self.mp = mp
        # Set once a watcher aborts a call because the turn was stopped.
        self.aborted = threading.Event()

    def send(
        self, request: ProviderRequest, safe_window: float = DEFAULT_SAFE_WINDOW,
    ) -> ProviderResponse:
        """Call, log, report usage, then check the answer — the provider chokepoint.

        Nothing here is decided from a reading of some earlier call. The request
        goes out, and what comes back is examined: a provider that refused for
        length raises ``ContextLimit`` (the client knows the words; only this layer
        knows whose turn it was), and a provider that answered with an occupancy
        past ``safe_window`` of the window gets its answer thrown away and raises
        the same exception. The tokens of both are spent, so both are logged.

        ``safe_window`` is the fraction of the window the sender asked to be held
        under, on the answer to this request. The MessageProcessor owns it and
        passes it with every send — :data:`DEFAULT_SAFE_WINDOW` is only what a
        sender with no opinion gets. The occupancy is the engine's own number for
        the request in hand, taken at face value; nothing here measures the request
        to predict it. When the provider reports no occupancy there is nothing to
        check, and the answer stands.

        A CHAT call that came back with a token count emits ``context_usage``:
        this is the one place both halves of the meter's fraction exist together
        (``window`` above, ``context_tokens`` below), and one call is exactly one
        move of it. A provider that reports no count is silent rather than zero —
        the surface hides a meter it has no reading for, and a fabricated 0 would
        read as a real, empty context.

        The call carries no timeout; a watcher ends it if the turn is stopped
        while it is in flight (:meth:`_abort_on_stop`). An unpinned row's window
        probe goes out over the same client, so the watcher covers it too."""
        config = self._select(request.type)
        client = build_client(config)
        done = threading.Event()
        threading.Thread(
            target=self._abort_on_stop, args=(client, done),
            name=f"provider-stop-{self.mp.turn_id}", daemon=True,
        ).start()
        try:
            window = _window_of(config, client)
            # Stamp the DTO before the client ever sees it: a client that asked its
            # own provider would be a second window for the same send.
            request.context_window = window
            try:
                api_reply = client.send(cast("ProviderApiRequest", request))
            except ContextLimit as limit:
                # The client knows the provider said "too long"; only this layer
                # knows whose turn it was. Attach it so the handler can compact.
                limit.mp = self.mp
                limit.window = limit.window or window
                raise
        finally:
            done.set()
        # Thin clients answer with the wire dataclass; the app runs on the
        # model. This chokepoint is the ONE conversion (field-for-field), and
        # it is what puts ``context_tokens`` — the reading the check below and
        # the ledger row are made from — in reach of everything downstream.
        response = ProviderResponse(**asdict(api_reply))
        self.mp.llm_log_service.record(response, channel=self.mp.channel if request.type is ProviderType.CHAT else None)
        occupied = response.context_tokens
        if request.type is ProviderType.CHAT and occupied is not None:
            self.mp.push_websocket(
                TurnSignal.context_usage(self.mp, occupied, window),
            )
        # The tokens are spent either way, which is why the call is logged first.
        # Whether the answer is worth keeping is the next question, and the engine's
        # own count for the request in hand answers it: past the safe window the
        # response goes out of reach — never handed to the MessageProcessor, which
        # would otherwise store a step it then has to compact past — and the turn
        # reacts through the same ContextLimit path a provider refusal takes.
        if occupied is not None and occupied > safe_window * window:
            logger.warning(
                "[ProviderService] turn %s: the answer occupied %s tokens, over %.0f%% of the "
                "%s-token window — the response is discarded and the turn compacts",
                self.mp.turn_id, occupied, safe_window * 100, window,
            )
            raise ContextLimit(
                f"Answer occupied {occupied} tokens, over {safe_window:.0%} of the {window}-token context window",
                self.mp, window=window, measured=occupied,
                provider=cast(str, config.get("platform") or ""),
                model=cast(str, config.get("model") or ""),
            )
        return response

    def _abort_on_stop(self, client: ProviderClient, done: threading.Event) -> None:
        """Abort ``client``'s in-flight call once this turn is stopped.

        Without a timeout a hung call would hold the turn forever; Stop is the
        way out. The aborted ``send`` raises, and the MessageProcessor's retry
        loop ends the turn instead of resending. It reads ``aborted``, set here
        before the abort, so a stop flag that fails to re-read there cannot turn
        the abort into a resend. One watcher per call: ``done`` is set the moment
        that call returns or raises."""
        while not done.wait(_STOP_POLL_S):
            if self.mp.turn_execution_service.should_stop():
                logger.info("[ProviderService] turn %s stopped — aborting its provider call", self.mp.turn_id)
                self.aborted.set()
                client.abort()
                return

    def context_limit(self, provider_type: ProviderType = ProviderType.CHAT) -> int:
        """Context window for ``provider_type`` — see :func:`_window_of`."""
        return _window_of(self._select(provider_type))

    def selected_provider(self) -> ProviderClient:
        """The resolved CHAT provider client (e.g. for prompt-template metadata)."""
        return self._resolve(ProviderType.CHAT)

    def resolve_thinking_mode(self) -> str | None:
        """Precedence: a config-pinned mode > the user's override > the turn's gated level."""
        return cast(
            "str | None",
            self.mp.config.thinking_mode or self.mp.thinking_override or self.mp.thinking_level,
        )

    def sanitize_args(self, value: object) -> object:
        """Strip leaked provider sentinel tokens (``<|...|>``) from tool args and trim
        surrounding whitespace, recursively.

        The trim is right for an argument the tool INTERPRETS — a path, a query, a
        city name — where padding is noise from the model's formatting. It is wrong
        for one the tool STORES, so an ability names those params in
        ``Ability.VERBATIM`` and :meth:`DispatchService._scrub_values` routes them
        around this method entirely."""
        if isinstance(value, str):
            for pattern in _LLM_SENTINEL_PATTERNS:
                value = pattern.sub("", value)
            return value.strip()
        if isinstance(value, list):
            return [self.sanitize_args(v) for v in value]
        if isinstance(value, dict):
            return {k: self.sanitize_args(v) for k, v in value.items()}
        return value

    def emit_retry(self, attempt: int, max_attempts: int, message: str) -> None:
        """Toast that an upstream resend is underway (§6.4 — no retry, one notice).
        The broadcast gate lives in ``mp.push_websocket``."""
        signal = TurnSignal.provider_retry(
            self.mp.turn_id, self.mp.config.type_value(), attempt, max_attempts, message,
        )
        self.mp.push_websocket(signal)

    def _select(self, provider_type: ProviderType) -> dict[str, object]:
        """Resolve the provider config dict for ``provider_type`` — the one per-turn selection read."""
        from services.provider_db_service import ProviderDbService  # noqa: PLC0415

        if provider_type is ProviderType.VISION:
            vision = ProviderDbService().get_vision_provider()
            if not vision:
                raise RuntimeError("VISION type requested but no vision provider configured")
            return dict(vision)
        if provider_type is ProviderType.DELEGATE:
            delegate = ProviderDbService().get_delegate_provider()
            if not delegate:
                raise RuntimeError("DELEGATE type requested but no delegate or selected provider configured")
            return dict(delegate)
        if provider_type is not ProviderType.CHAT:
            raise ProviderError(f"Unsupported provider type for send: {provider_type}")

        from services.provider_cache_service import ProviderCacheService  # noqa: PLC0415
        return dict(ProviderCacheService.chat_provider(self.mp.provider_id))

    def _resolve(self, provider_type: ProviderType) -> ProviderClient:
        """Build the thin transport client for ``provider_type``'s selected config."""
        return build_client(self._select(provider_type))
