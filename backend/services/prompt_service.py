"""PromptService — assembles the system/user/definition prompts for one turn
(§4.2 D8). System-prompt bodies live on each ProcessorConfig's ``system_prompt``
property; this service wraps them with runtime data on the two dynamic channels.

Channel dispatch (public methods take zero params — §2.4) is keyed off
:meth:`_channel` — ``self.mp.config.prompt_channel or self.mp.config.channel`` —
so a config whose ``channel`` is dynamic (EAMP's ``external-agent:{name}``) or
that reuses another channel's assembly (a subtask ⇒ its caller's) routes on its
declarative ``prompt_channel`` override. Every per-channel prompt body that used
to live on a frozen config side-car (its ``get_system_prompt`` /
``get_user_prompt`` / ``get_user_definition`` / ``get_image``) is relocated here
in Phase E — the configs are now pure declarative data. Each builder's docstring
names the config it was ported from.

Memory boundary (§3.11): every structured user-context read goes through a
sibling service — never a raw ``data_graph`` read here.

Cross-turn / cross-channel reads (skill-building's trigger-turn tool trail,
thread-gist's opener rows) are the trigger turn's identity — a DIFFERENT
(channel, turn_id) than the one in flight — carried on ``self.mp._trigger_channel``
/ ``self.mp._trigger_turn_id`` (§4.3, added by F1). A service reads its own
models, so those go straight through ``ToolCall`` / ``Transcript`` classmethods.

``self.mp.turn_handover`` is read by :meth:`_handover` to gate the post-compaction
continuity banner; the banner carries the first-person hand-over summary produced
by :class:`~services.turn_handover_service.TurnHandoverService` immediately before
the compactor erases the act trail.
"""

from __future__ import annotations

import base64
import logging
from typing import TYPE_CHECKING, cast

from abilities._delegate import replies_late, reply_follow_up
from abilities._registry import AbilityRegistry
from abilities.code_agent import CodeAgentAbility
from abilities.find_tools import FindToolsAbility
from abilities.message_parent import chat_turn, first_turn, later_turn
from abilities.pim import PimAbility
from abilities.plan import PlanAbility, plans
from abilities.recall import Recall
from abilities.subtask import SubtaskAbility, speaker
from abilities.web_browse import WebBrowseAbility
from abilities.web_search import WebSearchAbility
from configs.channels.external_agent import EAMPConfig
from configs.channels.memory_step import PROMPT_CHANNEL as MEMORY_STEP_PROMPT_CHANNEL
from configs.channels.user import UserConfig
from configs.enums.channels import Channel, delegate_type
from exceptions import UnroutedPromptChannel
from models.agent import Agent
from models.plan_task import PlanTask
from models.tool_call import ToolCall
from models.transcript import Transcript
from models.transcript_thinking import TranscriptThinking
from models.user_synthesis import UserSynthesisRow
from services.markup import PROMPT_TAGS
from services.personality.personality_service import personality_service
from services.locale_service import get_timezone_abbreviation, read_locale_fields
from services.time_formatter_service import TimeFormatterService

if TYPE_CHECKING:
    from typing import Protocol

    from controllers.message_processor import MessageProcessor

    class _ExternalAgentConfig(Protocol):
        _agent_name: str
        _project: str
        system_prompt: str

logger = logging.getLogger(__name__)

_CHANNEL_USER = Channel.USER
_CHANNEL_SCHEDULE = Channel.SCHEDULE
_CHANNEL_SKILLS_BUILDING = Channel.SKILLS_BUILDING
_CHANNEL_THREAD_GIST = Channel.DELEGATE_THREAD_GIST
_CHANNEL_VISION = Channel.DELEGATE_VISION
_CHANNEL_WEB_BROWSE = Channel.DELEGATE_WEB_BROWSE
_CHANNEL_WEB_SEARCH = Channel.DELEGATE_WEB_SEARCH
_CHANNEL_PIM = Channel.DELEGATE_PIM
_CHANNEL_CODE_AGENT = Channel.DELEGATE_CODE_AGENT
_CHANNEL_EXTERNAL_AGENT = "external_agent"
_CHANNEL_COMPACTION = Channel.COMPACTION
_CHANNEL_MEMORY_HYGIENE = Channel.MEMORY_HYGIENE
_CHANNEL_USER_SYNTHESIS = Channel.USER_SYNTHESIS
_CHANNEL_MEMORY_STEP = MEMORY_STEP_PROMPT_CHANNEL

_USER_DEFINITION_FALLBACK = (
    "The user is a real human. Treat this conversation as peer-to-peer dialogue."
)
_CONTENT_FIELD_PLACEHOLDER = "{{provider_content_field_name}}"
_MISSING_TS_PLACEHOLDER = "??? ????-??-?? ??:??"

#: The one timestamp shape every model-facing line PromptService builds is
#: stamped with: weekday, date, hour:minute in the user's local timezone
#: (e.g. ``Fri 2026-09-04 10:12``). History rows, the thread-gist rows and
#: the current input line all render through it, and the stamp is the
#: model's only time source.
_STAMP_FORMAT = "%a %Y-%m-%d %H:%M"

_HANDOVER_FRAME = (
    "You hit your context limit mid-task and are continuing the same task — "
    "this is not a new conversation. Below is the hand-over you produced. "
    "Trust it: do not re-verify or repeat completed work; continue from the "
    "pending list.\n\n{handover}"
)

#: Under the plan block on every step of a message's exchange: how to keep the
#: plan current. The block is re-read from the database each step, so a status
#: change shows on the very next request. A step's tool calls run in order, so
#: a status change riding just before the call it tracks costs no step of its
#: own and shows while that call runs. The closing updates ride with the
#: answer, which still ends the turn (``MessageProcessor._closes_plan``).
_PLAN_INSTRUCTION = (
    "Above is your plan for the current message: your own scratchpad for "
    "staying on track. The user already sees it, so never describe, restate or "
    "recap it in what you write. Keep it current as you work, but never spend "
    "a response on the plan alone. Tool calls in one response run in order, "
    "so put each status change in the same response as the work it tracks, "
    "just before that work's call: "
    f'{PlanAbility.NAME}(action="update", task=<number>, status="in_progress") as a '
    'task starts, status="done" once it is finished, "cancelled" when it is no '
    "longer needed. When new work appears — including a message the user sends "
    f'while you work — add it with {PlanAbility.NAME}(action="add"). Close the '
    "tasks still open in the same response as your final answer: that response "
    "ends your turn. A response's text comes before its tool calls and nothing "
    "follows them, so write the whole answer first, never a line saying you "
    "are about to give it."
)
#: The planning pre-pass's ask (``mp.planning``), shown above the catalogue of
#: the tools the model will have once its plan is saved, and followed by what
#: it may call right now (``_PLANNING_CALLS`` or ``_PLANNING_CALLS_AND_LOADS``).
_PLANNING_INSTRUCTION = (
    "Based on the user message and the memory available, identify a plan of "
    "action. Your plan should be between 1 & 10 steps. The plan should include "
    "the specific tasks you will need to perform to complete the task the user "
    f"asked you to perform. Use the '{PlanAbility.NAME}' tool to organise your thought and keep "
    "a to-do list of tasks in between compaction."
)
_PLANNING_CALLS = (
    f"Right now you can call only `{Recall.NAME}`, to look up more memory, and `{PlanAbility.NAME}`: "
    f'save the plan with {PlanAbility.NAME}(action="create"). The tools in the catalogue below '
    "become available once the plan is saved — plan with them in mind, but do "
    "not call them now."
)
#: For a config that pins ``find_tools``: the tools it loads while planning
#: are offered from the first step on, so loading them in the response that
#: saves the plan spares the turn a step spent looking them up.
_PLANNING_CALLS_AND_LOADS = (
    f"Right now you can call only `{Recall.NAME}`, to look up more memory, `{FindToolsAbility.NAME}`, "
    f"to load tools from the list below, and `{PlanAbility.NAME}`: save the plan with "
    f'{PlanAbility.NAME}(action="create"). Load the tools your plan needs with {FindToolsAbility.NAME} '
    "in the same response that saves the plan — they are ready the moment it is saved. The other "
    "tools in the catalogue become available then too — plan with them in mind, but do not call them now."
)
_NO_PLAN = f'You have no plan for the current message yet — create one first with {PlanAbility.NAME}(action="create").'

#: Added after the body on a turn whose subagent calls are answered
#: later (``replies_late``): hand longer work to a subagent, end the turn, and
#: pass its reply on when it arrives. Gated by the same rule that makes the
#: calls reply late, so being told so and doing so cannot drift apart.
_KEEPING_THE_CHAT_MOVING = (
    "\n\n## Keeping the chat moving\n\n"
    "Answer straight away when you already know the answer or can get it with "
    "one or two tool calls. Anything longer — research, browsing, coding, any "
    "job of several steps — goes to a subagent: "
    f"`{CodeAgentAbility.NAME}` for coding, `{WebBrowseAbility.NAME}` for working a website, "
    f"`{WebSearchAbility.NAME}` for research on the web, `{PimAbility.NAME}` for email, "
    f"calendar and contacts, `{SubtaskAbility.NAME}` for anything else. Load it with "
    f"`{FindToolsAbility.NAME}` when it is not among your tools yet, then start it, tell the "
    "user in a sentence or two what you started and that you will come back to "
    "them when it is done, and end your turn there. Never wait for a subagent and "
    "never guess its result. Its answer arrives later as a message labelled "
    '"Reply from <tool> #N": pass that result on to the user straight away — '
    "that is a quick answer, not new work to hand off."
)

#: The tag list the model is given, rendered from the sanitiser's own authority
#: (``markup.PROMPT_TAGS``) so widening or narrowing the contract rewrites this
#: instruction in the same edit. Built separately rather than inlined into an
#: f-string: the literal below carries ``{{provider_content_field_name}}``, which
#: an f-string would collapse to single braces before ``_substitute_content_field``
#: ever sees it.
_TAG_LIST = ", ".join(f"<{tag}>" for tag in PROMPT_TAGS)

#: The single source of the HTML output contract, shared by every channel whose
#: output is rendered to a human but a subagent's own, and gated by
#: ``ProcessorConfig.RENDERS_HTML``.
_RESPONSE_FORMAT = (
    """

────────────────────────────────

## Response format

In the {{provider_content_field_name}} field (what the user sees) format your response as HTML.
Specifically only use the following tags: """
    + _TAG_LIST
    + """
NEVER use markdown syntax. Use <b> not **, use <i> not _, use <h1> not #, use <ul><li> not - or *. No backtick fences. HTML tags only.
Avoid using table structures to represent data. If you do need to use tables, output in html only NEVER as markdown and keep column count under 4.

────────────────────────────────"""
)

#: What a subagent is told in place of the HTML contract: its answer reaches its
#: caller as text — on the chat, a reply shown as plain text, where markup would
#: show as raw tags.
#: Its stored rows are still sanitized (``RENDERS_HTML``), because the subagent
#: panel renders them as HTML.
_PLAIN_TEXT_REPLY = "\n\nReply with plain text, no markdown, formatting of any kind."



class PromptService:
    """Builds the three prompt pieces (system / user / definition) plus the
    vision image payload for the turn's channel, and the shared history/trail
    fragments they compose from."""

    def __init__(self, mp: MessageProcessor) -> None:
        self.mp = mp

    # ── public dispatch (channel-keyed, zero-param) ─────────────────────────

    def system_prompt(self) -> str:
        """The turn's system instruction block: the per-channel body, the
        hand-off section on a turn whose subagent calls are answered later
        (``replies_late``: the person's chat, never a subtask though it
        shares its body), the shared response-format
        contract on any channel that renders to a human (``RENDERS_HTML``) —
        a subagent's own turn is told to reply in plain text instead — then
        the user's locale line on every channel — the one place all
        system-prompt assembly and placeholder substitution lands."""
        base = self._system_prompt_body()
        if replies_late(self.mp.config.type()):
            base += _KEEPING_THE_CHAT_MOVING
        if self.mp.config.RENDERS_HTML:
            subagent = delegate_type(self.mp.config.channel) is not None
            base += _PLAIN_TEXT_REPLY if subagent else _RESPONSE_FORMAT
        if locale := self.locale_line():
            base += f"\n\n{locale}"
        return self._substitute_content_field(base)

    @staticmethod
    def locale_line() -> str:
        """The user's locale as one trailing system-prompt line: where they
        are, their timezone as an abbreviation, their language and currency —
        read from the persisted heartbeat, so it lives in the cache-warm system
        block on every channel instead of riding the user message. Each clause
        appears only when the heartbeat carries it; no heartbeat, no line. The
        heartbeat's device groups never render — the model asks ``user_device``
        for them."""
        fields = read_locale_fields()
        clauses: list[str] = []
        if fields.get("location_name"):
            clauses.append(f"User is currently in {fields['location_name']}.")
        if abbreviation := get_timezone_abbreviation():
            clauses.append(f"The timezone is {abbreviation}.")
        language, currency = fields.get("language"), fields.get("currency")
        if language and currency:
            clauses.append(f"They prefer {language} and use the currency {currency}.")
        elif language:
            clauses.append(f"They prefer {language}.")
        elif currency:
            clauses.append(f"They use the currency {currency}.")
        if not clauses:
            return ""
        return " ".join(clauses) + " Use this information to better tailor your response."

    def _system_prompt_body(self) -> str:
        """The per-channel system block.

        Static channels carry their prompt as the ``system_prompt`` property on
        their ProcessorConfig (pure declarative data). The two dynamic channels
        — ``UserConfig`` (and its subclass, a user subtask) and
        ``EAMPConfig`` — wrap that base literal with runtime data (voice line,
        provider content-field, resolved names) here. Branching is on the config
        class, never the channel string, so subclass routing is automatic; what
        only one kind of turn is told is added by :meth:`system_prompt`."""
        config = self.mp.config
        if isinstance(config, UserConfig):
            return self._user_system_prompt()
        if isinstance(config, EAMPConfig):
            return self._external_agent_system_prompt()
        return config.system_prompt

    def user_definition(self) -> str:
        """``UserConfig.get_user_definition``: the newest ``user_synthesis``
        version via :class:`UserSynthesisRow`, or the peer-to-peer fallback."""
        return UserSynthesisRow.latest_content() or _USER_DEFINITION_FALLBACK

    def user_prompt(self) -> str:
        """The turn's user-message body (:meth:`_channel_prompt`), followed by
        the current message's plan (:meth:`_plan_section`) on a config that
        plans. The plan goes last so the history and trail above it stay a
        stable, cacheable prefix while its statuses change."""
        body = self._channel_prompt()
        plan = self._plan_section()
        return f"{body}\n\n{plan}" if plan else body

    def _channel_prompt(self) -> str:
        """The turn's user-message body, ported from each config's
        ``get_user_prompt``.

        A channel with no arm below raises :class:`UnroutedPromptChannel` rather
        than returning an empty body. The sole caller is ``_build_messages`` on
        the drive thread, so the raise stamps the turn CRASHED naming the
        unrouted channel — the wiring error — instead of sending a contentless
        message and letting the provider decide whether to answer nonsense or
        reject it (Case V)."""
        channel = self._channel()
        if channel == _CHANNEL_USER:
            return self._user_prompt()
        if channel == _CHANNEL_SCHEDULE:
            return self._schedule_prompt()
        if channel == _CHANNEL_MEMORY_HYGIENE:
            return self._memory_hygiene_prompt()
        if channel == _CHANNEL_MEMORY_STEP:
            return self._memory_step_prompt()
        if channel == _CHANNEL_SKILLS_BUILDING:
            return self._skill_suggestion_prompt()
        if channel == _CHANNEL_THREAD_GIST:
            return self._thread_gist_prompt()
        if channel == _CHANNEL_WEB_BROWSE:
            return self._web_browse_prompt()
        if channel == _CHANNEL_WEB_SEARCH:
            return self._web_search_prompt()
        if channel == _CHANNEL_PIM:
            return self._pim_prompt()
        if channel == _CHANNEL_CODE_AGENT:
            return self._code_agent_prompt()
        if channel == _CHANNEL_EXTERNAL_AGENT:
            return self._external_agent_prompt()
        # vision, compaction and user_synthesis pass the raw
        # input straight through.
        if channel in (
            _CHANNEL_VISION,
            _CHANNEL_COMPACTION,
            _CHANNEL_USER_SYNTHESIS,
        ):
            return self.mp.raw_input
        raise UnroutedPromptChannel(channel)

    def image(self) -> dict[str, str] | None:
        """``VisionConfig.get_image``: the vision turn's attached image as a
        base64 payload, read from ``self.mp.metadata`` (keys ``image_path`` /
        ``mime_type``). ``None`` when no image is attached — every non-vision
        channel and a vision turn without a path."""
        meta = self.mp.metadata or {}
        path = meta.get("image_path")
        if not path:
            return None
        with open(cast("str", path), "rb") as fh:
            data = base64.b64encode(fh.read()).decode()
        return {"data": data, "mime_type": cast("str", meta.get("mime_type")) or "image/png"}

    # ── shared assembly fragments ────────────────────────────────────────────

    def previous_messages(self, drop_oldest: int = 0) -> str:
        """The ``## Previous Messages`` block body (no header): this turn's
        history view (``self.mp.transcript_service.read()``), each row formatted
        ``[local-ts] Role: content``. ``drop_oldest`` lets a caller (e.g. the history compactor, shrinking its
        own input) drop the N oldest rows — a genuine external count, not
        mp-reachable. Each row is its stored content alone: the compactor, the
        memory step and memory hygiene write what they read here into stored
        prose, so nothing worked out per turn rides it."""
        rows = self.mp.transcript_service.read()[drop_oldest:]
        if not rows:
            return ""
        lines: list[str] = []
        for row in rows:
            fields = row.to_dict()
            raw_role = cast("str", fields.get("role") or "unknown")
            content = cast("str", fields.get("content") or "").replace("\n", " ").strip()
            ts = self._format_ts(cast("str | None", fields.get("created_at")))
            role_label = speaker(row) or ("Assistant" if raw_role == "assistant" else raw_role)
            lines.append(f"[{ts}] {role_label}: {content}")
        return "\n".join(lines)

    def act_trail(self) -> str:
        """The current exchange's tool-call trail, rendered ``[tool] params →
        result`` one call per line. Scoped to this MP recursion instance
        (``by_exchange``), so a reply sharing the turn sees only its own
        calls — a prior exchange's raw trail lives on in the DB but
        leaves context once that exchange synthesises (its synthesis carries
        forward via Previous Messages). A mid-exchange compaction resets the
        visible trail: only calls after the most recent ``chat_history_compactor``
        marker render, mirroring the pre-rewrite ``_render_act_trail``.

        Each call renders as the model was shown it when it ran
        (``tool_call_service.shown``): the stored bare result plus any
        follow-up block or loop-guard steer, which are held for this exchange
        only and never stored.

        The turn-0 auto-seed recall (``"_auto": true`` in its params) renders as
        a ``[background_memory]`` context block instead of a tool-call row — a
        seed presented as a call teaches the model that every turn opens with a
        memory invocation. Same envelope body, relabeled wrapper; the
        ``tool_calls`` row is untouched (episodic dedup and telemetry read it
        there).

        Interim-prose interleave: before the first surviving call anchored to
        each assistant row of the current exchange, ``act_trail`` emits a line
        ``[interim_response] <row content with newlines flattened to spaces>``.
        Calls anchored directly to the input row (``transcript_id == mp.uid``)
        render without an interim prefix; an assistant row anchoring no calls
        (the final synthesis) never triggers an interim line unless a joined
        message was taken in after it (below); assistant rows
        from a prior exchange never surface — ``exchange_assistant_rows``
        floors at ``mp.uid`` so only this exchange's steps are in the lookup.
        A chat-history compaction anchors to one assistant row and becomes the
        interim cutoff: that row's interim prose AND its ordinary calls are
        dropped (``call.id <= last_compaction``), while rows written after the
        compactor marker still render with their interim prose.

        Thinking-trace interleave: before the first surviving call (or interim
        prose) anchored to each transcript id of the current exchange,
        ``act_trail`` emits that anchor's stored thinking traces (in row order),
        each wrapped ``[thinking]{trace}[end_thinking]``. Generation order was
        think → prose → tools, so the trail reads that way. Traces anchored to
        a row with no surviving call (an empty-completion steer at the exchange
        input row, or a trace-only exchange) are emitted before the call trail —
        chronologically they precede every call-bearing anchor — so no step's
        trace is dropped and the prompt-level guard still renders a trace-only
        trail.

        Joined messages: each message the loop has taken in
        (``mp.consumed_joins``) renders as a stamped ``user:`` line — the same
        shape as this turn's own input line — right after the last line of the
        assistant row it was filed under (that row's thinking and prose lead
        in when no call did). That is the order the model saw them in, not
        the order they arrived: a message sent while a call was in flight
        follows that call's reply and tool results. A message taken in before
        a compaction still renders — the compaction folds earlier turns, never
        this exchange — and one not yet taken in does not. A joined message
        renders its own text alone: the waiting reminder follows only this
        turn's input line (:meth:`_user_prompt`). With nothing joined the trail
        is unchanged."""
        calls = self.mp.tool_call_service.by_exchange()
        last_compaction = max(
            (cast("int", call.id) for call in calls if call.tool_name == "chat_history_compactor"),
            default=0,
        )
        cutoff = max(
            (call.transcript_id for call in calls if call.tool_name == "chat_history_compactor"),
            default=0,
        )
        interim_rows = self.mp.transcript_service.exchange_assistant_rows()
        interim: dict[int, str] = {}
        for row in interim_rows:
            content = cast("str", row.to_dict().get("content") or "")
            if not content or not content.strip():
                continue
            interim[cast("int", row.id)] = content.replace("\n", " ").strip()
        thinking_rows = TranscriptThinking.by_exchange(self.mp.channel, self.mp.turn_id, self.mp.uid)
        thinking: dict[int, list[str]] = {}
        for think_row in thinking_rows:
            tid = think_row.transcript_id
            if tid <= cutoff:
                continue
            trace = think_row.thinking_trace
            if not trace or not trace.strip():
                continue
            thinking.setdefault(tid, []).append(trace)
        joins = self.mp.consumed_joins
        emitted: set[int] = set()
        parts: list[str] = []

        def lead_in(tid: int) -> None:
            if tid not in emitted and tid > cutoff:
                parts.extend(f"[thinking]{trace}[end_thinking]" for trace in thinking.get(tid, ()))
                if tid in interim:
                    parts.append(f"[interim_response] {interim[tid]}")
                emitted.add(tid)

        def joined_after(tid: int) -> None:
            lead_in(tid)
            parts.extend(
                f"[{self._format_ts(row.created_at)}] {speaker(row) or 'user'}: {row.content}"
                for row in joins[tid]
            )

        # Traces anchored to rows that never got a call (an empty-completion
        # steer at the exchange input row) precede every call-bearing anchor
        # chronologically — emit them first so no step's trace is dropped.
        called_tids = {call.transcript_id for call in calls}
        for tid in sorted(t for t in thinking if t not in called_tids and t not in joins):
            for trace in thinking[tid]:
                parts.append(f"[thinking]{trace}[end_thinking]")
            emitted.add(tid)
        pending = sorted(joins, reverse=True)
        for call in calls:
            if call.tool_name == "chat_history_compactor" or cast("int", call.id) <= last_compaction:
                continue
            result = self.mp.tool_call_service.shown(call)
            tid = call.transcript_id
            while pending and pending[-1] < tid:
                joined_after(pending.pop())
            lead_in(tid)
            if call.tool_name == Recall.NAME and '"_auto": true' in call.params:
                body = result.split("\n", 1)[1] if "\n" in result else result
                parts.append(
                    f"[background_memory]\n{body}".replace("[end:recall]", "[end:background_memory]")
                )
                continue
            parts.append(f"[{call.tool_name}] {call.params} → {result}")
        while pending:
            joined_after(pending.pop())
        return "\n".join(parts)

    # ── dispatch + safe-fragment helpers ─────────────────────────────────────

    def _plan_section(self) -> str:
        """The current message's plan as a ``[plan]`` block plus how to keep it
        current, or the instruction to create one when there is none yet.
        Read from the database on every step, keyed by this exchange's input
        row, so it reflects the latest update and leaves the context once the
        exchange settles. ``""`` when the config does not plan
        (:func:`~abilities.plan.plans`) or the turn has no input row."""
        if not plans(self.mp.config) or self.mp.uid is None:
            return ""
        if self.mp.planning:
            return self._planning_section()
        tasks = PlanTask.for_transcript(self.mp.uid)
        if not tasks:
            return _NO_PLAN
        lines = "\n".join(f"{t.position}. [{t.status}] {t.title} — {t.task}" for t in tasks)
        return f"[plan]\n{lines}\n[end:plan]\n{_PLAN_INSTRUCTION}"

    def _planning_section(self) -> str:
        """The planning pre-pass's ask: the instruction and what may be called
        now, then every tool the config pins beyond ``recall``, ``plan`` and
        ``find_tools`` as a catalogue the model plans with but cannot call yet
        — and, when it pins ``find_tools``, the roster that tool loads from,
        which the model may load from while it plans."""
        pinned = self.mp.config.always_available
        loads = FindToolsAbility.NAME in pinned
        lines: list[str] = []
        for name in pinned:
            if name in (Recall.NAME, PlanAbility.NAME, FindToolsAbility.NAME):
                continue
            try:
                ability = AbilityRegistry.get(name)
            except KeyError:  # build_tools logs an unknown pinned name every request
                continue
            lines.append(f"- `{name}`: {ability.get_search_tooltip() or ability.get_summary()}")
        catalogue = "\n".join(lines)
        if loads:
            catalogue += f"\n\nTools `{FindToolsAbility.NAME}` can load:\n{FindToolsAbility.tools_index()}"
        calls = _PLANNING_CALLS_AND_LOADS if loads else _PLANNING_CALLS
        return f"{_PLANNING_INSTRUCTION}\n\n{calls}\n\n[tool_catalogue]\n{catalogue}\n[end:tool_catalogue]"

    def _channel(self) -> str:
        """The dispatch key: the config's ``prompt_channel`` override, or its
        ``channel`` when unset (§2.5 — the one declarative routing field)."""
        return self.mp.config.prompt_channel or self.mp.config.channel

    def _prev(self) -> str:
        """:meth:`previous_messages`, guarded — a history-render hiccup must
        never crash the turn (the pre-rewrite builders each wrapped this)."""
        try:
            return self.previous_messages()
        except Exception as exc:  # noqa: BLE001 — a history-render hiccup must not crash the turn
            logger.debug("[PromptService] previous_messages failed: %s", exc)
            return ""

    def _trail(self) -> str:
        """:meth:`act_trail`, guarded: a trail-render failure logs and must
        not crash the turn."""
        try:
            return self.act_trail()
        except Exception as exc:  # noqa: BLE001 — a trail-render hiccup must not crash the turn
            logger.warning("[PromptService] act_trail failed: %s", exc, exc_info=True)
            return ""

    def _handover(self) -> str:
        """The post-compaction continuity banner, or ``""`` when there is no
        hand-over stored on this turn."""
        if not self.mp.turn_handover:
            return ""
        return _HANDOVER_FRAME.format(handover=self.mp.turn_handover)

    # ── UserConfig (channel="user") ──────────────────────────────────────────

    def _task(self) -> str:
        """This turn's input as the model reads it — the one read of it every
        builder goes through. The stored row always keeps the bare input, so
        later history shows it alone; what wraps it is added here, on read:

        * a subagent's first turn (a spawn's ``metadata["agent"]``): the task
          in its first-turn template, with the first row of the turn that
          spawned it as context (:func:`~abilities.message_parent.first_turn`);
        * a subagent's later turn (``mp.previous_turn_id``, its turn before
          this one): the chat's message beside what that turn last delivered
          with ``message_parent``, or, when it delivered nothing, the message
          word for word — a steer (:func:`~abilities.message_parent.later_turn`);
        * a chat turn a subagent's ``message_parent`` message opened (its
          ``metadata["tool_call_id"]`` is that call): the message in the
          template asking for the reply
          (:func:`~abilities.message_parent.chat_turn`);
        * every other turn: the input itself."""
        mp = self.mp
        if mp.agent is not None and isinstance(mp.metadata.get("agent"), Agent):
            return first_turn(mp.agent, mp.raw_input)
        if mp.previous_turn_id is not None:
            return later_turn(mp.channel, mp.previous_turn_id, mp.raw_input)
        return chat_turn(cast("int | None", mp.metadata.get("tool_call_id")), mp.raw_input)

    def _user_system_prompt(self) -> str:
        """``UserConfig``: the voice line (cache-warm prefix) over the config's
        ``system_prompt`` base literal. Runs for ``UserConfig`` and its
        subclass (a user subtask), so nothing here is the chat's
        alone: the chat's hand-off section is added by :meth:`system_prompt`."""
        try:
            voice_line = f"When responding; {personality_service.get_voice()}"
            prompt = f"{voice_line}\n\n{self.mp.config.system_prompt}"
            return prompt
        except Exception as exc:  # noqa: BLE001 — a prompt build hiccup must not crash the turn
            logger.warning("[PromptService] user system prompt build failed: %s", exc)
            return ""

    def _user_prompt(self) -> str:
        """``UserConfig.get_user_prompt``: user definition, the ``## Previous
        Messages`` block, a blank line, the post-compaction banner (when
        present), the stamped input line, then this turn's act trail. The
        input line carries the turn's stamp (the model's only time source);
        the heartbeat never rides the user message — its locale line sits at
        the bottom of the system prompt. A delegate reply carrying an answer
        is followed by its tool's follow-up block, built from the answer row
        this turn holds in its metadata (:func:`reply_follow_up`). On every
        step the input line, whoever sent it, is followed by the waiting
        reminder this turn worked out as it opened (``mp.waiting_reminder``,
        :func:`~abilities.message_parent.waiting_reminder`) when it names any
        subagent — read here alone, never stored."""
        parts: list[str] = []

        user_def = self.user_definition()
        if user_def:
            parts.append(user_def)

        prev = self._prev()
        if prev:
            parts.append(f"## Previous Messages\n{prev}")

        parts.append("")

        handover = self._handover()
        if handover:
            parts.append(handover)

        anchor = self.mp.transcript_service.anchor_row()
        response_id = cast("int | None", self.mp.metadata.get("response_id"))
        label, follow_up = (
            (speaker(anchor), reply_follow_up(anchor, response_id))
            if anchor is not None else (None, "")
        )
        parts.append(f"[{self._input_stamp(anchor)}] {label or 'user'}: {self._task()}{follow_up}")
        if self.mp.waiting_reminder:
            parts.append(self.mp.waiting_reminder)

        trail = self._trail()
        if trail:
            parts.append(trail)

        return "\n".join(parts)

    def _substitute_content_field(self, body: str) -> str:
        """``substitute_provider_content_field``: replace the
        ``{{provider_content_field_name}}`` placeholder with the selected
        provider's content-field label. Best-effort — placeholder absent or
        resolution failure leaves ``body`` unchanged."""
        if _CONTENT_FIELD_PLACEHOLDER not in body:
            return body
        try:
            label = self.mp.provider_service.selected_provider().CONTENT_FIELD_LABEL
        except Exception:  # noqa: BLE001 — a missing/misconfigured provider must not crash the turn
            label = None
        return body.replace(_CONTENT_FIELD_PLACEHOLDER, label) if label else body

    # ── ScheduledConfig (channel="schedule") ─────────────────────────────────

    def _schedule_prompt(self) -> str:
        """``ScheduledConfig.get_user_prompt``: previous messages, the
        (stamped) scheduled task, then this turn's act trail — joined by blank
        lines."""
        parts: list[str] = []
        prev = self._prev()
        if prev:
            parts.append(f"## Previous Messages\n{prev}")
        handover = self._handover()
        if handover:
            parts.append(handover)
        anchor = self.mp.transcript_service.anchor_row()
        label = speaker(anchor) if anchor is not None else None
        parts.append(f"[{self._input_stamp(anchor)}] {label or 'Scheduled task'}:\n{self._task()}")
        trail = self._trail()
        if trail:
            parts.append(trail)
        return "\n\n".join(parts)

    # ── MemoryHygieneConfig (channel="memory_hygiene") ─────────────────────

    def _memory_hygiene_prompt(self) -> str:
        """``MemoryHygieneConfig.get_user_prompt``: previous messages, the day-window
        listing, then this turn's act trail — joined by blank lines."""
        parts: list[str] = []
        prev = self._prev()
        if prev:
            parts.append(f"## Previous Messages\n{prev}")
        handover = self._handover()
        if handover:
            parts.append(handover)
        parts.append(self.mp.raw_input)
        trail = self._trail()
        if trail:
            parts.append(trail)
        return "\n\n".join(parts)

    # ── MemoryStepConfig (prompt_channel="memory_step") ──────────────────────

    def _memory_step_prompt(self) -> str:
        """``MemoryStepConfig``: the transcript window the step records, then
        this turn's act trail — joined by blank lines.

        There is no input line. The step's instruction lives entirely in its
        system prompt, so the body is the conversation it is being asked to
        look at: the newest ``history_limit`` rows above the compaction
        watermark, under the same ``## Previous Messages`` heading every other
        channel uses. When a checkpoint exists, ``CompactionService.checkpoint``
        wraps this body with the prose covering everything below the
        watermark."""
        parts: list[str] = []
        prev = self._prev()
        if prev:
            parts.append(f"## Previous Messages\n{prev}")
        trail = self._trail()
        if trail:
            parts.append(trail)
        return "\n\n".join(parts)

    # ── SkillSuggestionConfig (channel="skills_building") ────────────────────

    def _skill_suggestion_prompt(self) -> str:
        """``SkillSuggestionConfig.get_user_prompt``: the trigger turn's original
        request and its FULL tool-call trail — every ``ToolCall.by_turn`` row
        rendered ``[tool] params → result`` with NO compaction filtering (this
        channel judges the raw workflow, unlike :meth:`act_trail`)."""
        trigger_channel = self.mp._trigger_channel
        trigger_turn_id = self.mp._trigger_turn_id
        rows: list[ToolCall] = []
        if trigger_channel is not None and trigger_turn_id is not None:
            rows = ToolCall.by_turn(trigger_channel, trigger_turn_id)
        parts = [
            f"## Original User Request\n{self.mp.raw_input or ''}",
            f"\n## Completed ACT Loop Trail ({len(rows)} iterations)",
        ]
        parts.extend(
            f"[{row.tool_name}] {row.params or '{}'} → {row.result or ''}" for row in rows
        )
        return "\n".join(parts)

    # ── ThreadGistConfig (channel="delegate:thread_gist") ────────────────────

    def _thread_gist_prompt(self) -> str:
        """``ThreadGistConfig.get_user_prompt``: the trigger thread's opening
        message — its first non-assistant row — and its first reply, the row
        its settle0 points at, each rendered ``[local-ts] content`` with
        newlines flattened to spaces; full text, never truncated. The first
        reply is included only when it exists with non-blank content. Empty
        when there is no trigger turn or no non-assistant row."""
        trigger_channel = self.mp._trigger_channel
        trigger_turn_id = self.mp._trigger_turn_id
        if trigger_channel is None or trigger_turn_id is None:
            return ""
        rows = Transcript.by_turn(trigger_channel, trigger_turn_id)
        opening = next((r for r in rows if r.get("role") != "assistant"), None)
        if opening is None:
            return ""
        settle = Transcript.settle0(trigger_channel, trigger_turn_id)
        reply = next((r for r in rows if settle is not None and r.get("id") == settle), None)
        lines = ["# User Message Prompt", "## Opening Message"]
        ts = self._format_ts(cast("str | None", opening.get("created_at")))
        content = cast("str", opening.get("content") or "").replace("\n", " ").strip()
        lines.append(f"[{ts}] {content}")
        if reply is not None:
            reply_content = cast("str", reply.get("content") or "").replace("\n", " ").strip()
            if reply_content:
                ts = self._format_ts(cast("str | None", reply.get("created_at")))
                lines.append("## First Reply")
                lines.append(f"[{ts}] {reply_content}")
        return "\n".join(lines)

    # ── typed subagents (web_browse, web_search, pim, code_agent) ────────────

    def _delegate_prompt(self, heading: str) -> str:
        """A typed subagent's prompt: its own earlier turns under ``## Previous
        Messages`` (the guarded history read, so compaction and the context
        limit apply), the stamped input under ``heading``, then this turn's act
        trail — joined by blank lines. The stamped line is the subagent's only
        clock."""
        parts: list[str] = []
        prev = self._prev()
        if prev:
            parts.append(f"## Previous Messages\n{prev}")
        parts.append(f"[{self._input_stamp()}] {heading}:\n{self._task()}")
        trail = self._trail()
        if trail:
            parts.append(trail)
        return "\n\n".join(parts)

    # ── WebBrowseConfig (channel="delegate:web_browse:{agent_id}", prompt_channel="delegate:web_browse") ──

    def _web_browse_prompt(self) -> str:
        """``WebBrowseConfig.get_user_prompt``: :meth:`_delegate_prompt` under
        the browsing goal."""
        return self._delegate_prompt("Browsing goal")

    # ── WebSearchConfig (channel="delegate:web_search:{agent_id}", prompt_channel="delegate:web_search") ──

    def _web_search_prompt(self) -> str:
        """``WebSearchConfig.get_user_prompt``: :meth:`_delegate_prompt` under
        the research query."""
        return self._delegate_prompt("Research query")

    # ── PimConfig (channel="delegate:pim:{agent_id}", prompt_channel="delegate:pim") ──

    def _pim_prompt(self) -> str:
        """``PimConfig.get_user_prompt``: :meth:`_delegate_prompt` under the
        personal-information instruction."""
        return self._delegate_prompt("Instruction")

    # ── CodeAgentConfig (channel="delegate:code_agent:{agent_id}", prompt_channel="delegate:code_agent") ──

    def _code_agent_prompt(self) -> str:
        """``CodeAgentConfig.get_user_prompt``: :meth:`_delegate_prompt` under
        the coding task.

        This string is the delegate's ENTIRE input — its own earlier turns,
        the task, its trail — and the stamped Task line is its only clock: the
        World State block no longer rides along (the input stamp is the model's
        only time source), and a coding agent that cannot date its own work
        writes wrong dates into the files it creates. Kept as its own builder
        rather than remapped onto the user channel through ``prompt_channel`` —
        a task is a hand-off, not a user utterance, and that assembly would
        also inject the user-identity synthesis and a post-compaction banner
        naming a tool this channel does not pin."""
        return self._delegate_prompt("Task")

    # ── EAMPConfig (channel="external-agent:{name}", prompt_channel="external_agent") ──

    def _external_agent_definition(self) -> str:
        """``EAMPConfig.get_user_definition``: the static agent identity string
        from the config's captured ``_agent_name`` / ``_project``."""
        config = cast("_ExternalAgentConfig", self.mp.config)
        return (
            f"The user is {config._agent_name}, an external agent. "
            f"This conversation is about: {config._project}."
        )

    def _external_agent_system_prompt(self) -> str:
        """``EAMPConfig.get_system_prompt``: the external-agent producer body
        with the user's first name resolved from the latest user synthesis and
        the agent/project placeholders filled — prefixed with the agent identity
        definition. Any failure yields ``""`` (the pre-rewrite try/except
        contract)."""
        config = cast("_ExternalAgentConfig", self.mp.config)
        try:
            body = config.system_prompt
            # Bullet-form synthesis opens with punctuation — only a clean
            # leading word can be read as the user's name.
            tokens = UserSynthesisRow.latest_content().split()
            user_name = tokens[0] if tokens and tokens[0].isalpha() else "the user"
            body = (
                body
                .replace("{user_name}", user_name)
                .replace("{agent_name}", config._agent_name)
                .replace("{project_or_task_name}", config._project)
            )
            return f"{self._external_agent_definition()}\n\n{body}"
        except Exception as exc:  # noqa: BLE001 — a prompt build hiccup must not crash the turn
            logger.warning("[PromptService] external_agent system prompt build failed: %s", exc)
            return ""

    def _external_agent_prompt(self) -> str:
        """``EAMPConfig.get_user_prompt``: previous messages, a blank line, the
        stamped input line, then this turn's act trail — joined by single
        newlines (the input line comes BEFORE the trail, the pre-rewrite
        ordering)."""
        parts: list[str] = []
        prev = self._prev()
        if prev:
            parts.append(f"## Previous Messages\n{prev}")
        parts.append("")
        parts.append(f"[{self._input_stamp()}] user: {self._task()}")
        trail = self._trail()
        if trail:
            parts.append(trail)
        return "\n".join(parts)

    # ── formatting helpers ───────────────────────────────────────────────────

    def _input_stamp(self, anchor: Transcript | None = None) -> str:
        """The stamp for THIS turn's input line, rendered in :data:`_STAMP_FORMAT`
        through :meth:`_format_ts` — the same formatter the history rows use:
        the ``created_at`` of this turn's anchoring input row (id ``mp.uid``,
        looked up once via :meth:`TranscriptService.anchor_row`), or
        ``mp.execution.started_at`` — the ISO-8601 UTC stamp
        :class:`TurnExecutionService.open` wrote — when the channel has no
        input row (``mp.uid`` is None). This stamp is the model's only time
        source, so the two paths share the one local-time formatter rather
        than each carrying its own."""
        row = anchor if anchor is not None else self.mp.transcript_service.anchor_row()
        if row is not None:
            return self._format_ts(row.created_at)
        execution = self.mp.execution
        if execution is not None:
            return self._format_ts(execution.started_at)
        logger.warning("[PromptService] no input row and no execution to stamp the input line from")
        return _MISSING_TS_PLACEHOLDER

    def _format_ts(self, raw: str | None) -> str:
        """``_format_ts``: one timestamp in the user's local timezone rendered
        in :data:`_STAMP_FORMAT` — the single shape every model-facing line's
        stamp takes (history rows, thread-gist rows, the current input) — or
        the placeholder on a missing/unparseable value."""
        if raw is None or not raw.strip():
            logger.warning("[PromptService] missing or blank timestamp")
            return _MISSING_TS_PLACEHOLDER
        formatted = TimeFormatterService.local(raw, _STAMP_FORMAT)
        if formatted is None:
            logger.warning("[PromptService] unparseable timestamp=%r", raw)
            return _MISSING_TS_PLACEHOLDER
        return formatted
