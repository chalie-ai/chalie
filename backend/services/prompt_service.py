from __future__ import annotations

import base64
import logging
from typing import TYPE_CHECKING, cast

from abilities._delegate import replies_late, reply_follow_up
from abilities.code_agent import CodeAgentAbility
from abilities.find_tools import FindToolsAbility
from abilities.memory_write import MemoryWrite
from abilities.message_parent import chat_turn, first_turn, later_turn
from abilities.pim import PimAbility
from abilities.plan import PlanAbility, plans
from abilities.subtask import SubtaskAbility, speaker
from abilities.web_browse import WebBrowseAbility
from abilities.web_search import WebSearchAbility
from configs.channels.external_agent import EAMPConfig
from configs.channels.user import UserConfig
from configs.enums.channels import Channel, delegate_type
from exceptions import UnroutedPromptChannel
from models.agent import Agent
from models.memory import MemoryRow
from models.transcript import Transcript
from models.transcript_thinking import TranscriptThinking
from models.user_synthesis import UserSynthesisRow
from services.markup import PROMPT_TAGS
from services.personality.personality_service import personality_service
from services.locale_service import get_timezone_abbreviation, read_locale_fields
from services.time_formatter_service import TimeFormatterService
from services.turn_compaction_service import TurnCompactionService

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
_CHANNEL_THREAD_GIST = Channel.DELEGATE_THREAD_GIST
_CHANNEL_VISION = Channel.DELEGATE_VISION
_CHANNEL_WEB_BROWSE = Channel.DELEGATE_WEB_BROWSE
_CHANNEL_WEB_SEARCH = Channel.DELEGATE_WEB_SEARCH
_CHANNEL_PIM = Channel.DELEGATE_PIM
_CHANNEL_CODE_AGENT = Channel.DELEGATE_CODE_AGENT
_CHANNEL_EXTERNAL_AGENT = "external_agent"
_CHANNEL_COMPACTION = Channel.COMPACTION
_CHANNEL_MEMORY_HYGIENE = Channel.MEMORY_HYGIENE
_CHANNEL_MEMORY_CONVERSION = Channel.MEMORY_CONVERSION
_CHANNEL_USER_SYNTHESIS = Channel.USER_SYNTHESIS

_USER_DEFINITION_FALLBACK = (
    "The user is a real human. Treat this conversation as peer-to-peer dialogue."
)
_CONTENT_FIELD_PLACEHOLDER = "{{provider_content_field_name}}"
_MISSING_TS_PLACEHOLDER = "??? ????-??-?? ??:??"

_STAMP_FORMAT = "%a %Y-%m-%d %H:%M"

_TURN_COMPACTION_FRAME = (
    "## Work so far\n"
    "{summary}\n\n"
    "Work so far holds the results of the steps you already performed on the "
    "current task. Continue working to complete the task; don't redo finished work."
)

_MEMORY_POINTER_HEADER = (
    "Memories whose keywords appear in this message "
    "(memory_read opens one, memory_search finds more):"
)

_PLAN_FIRST = (
    "\n\nWhen the user asks you to perform a multi-step process always use the "
    f"`{PlanAbility.NAME}` tool first and make a plan on how you'll be tackling the work."
)
_LOAD_WITH_PLAN = (
    f" Load all the tools you may need via `{FindToolsAbility.NAME}` in the same step "
    f"when you submit the `{PlanAbility.NAME}`."
)
_KEEP_PLAN_CURRENT = (
    " The plan keeps the user informed about your progress so make sure to keep "
    "each plan item updated to its current state whenever a plan item is "
    "completed, in progress or cancelled. Update the plan in the same step as "
    "the work it reports on, never in a step of its own."
)

_SAVING_MEMORIES = (
    "\n\n## Memory\n\n"
    "Save anything from this conversation worth remembering: facts about the person, "
    "their plans, decisions and why, and corrections. Some of it may already be stored, "
    "so check before writing and update rather than duplicate. "
    f"Follow {MemoryWrite.NAME}'s instructions."
)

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

_TAG_LIST = ", ".join(f"<{tag}>" for tag in PROMPT_TAGS)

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

_PLAIN_TEXT_REPLY = "\n\nReply with plain text, no markdown, formatting of any kind."


class PromptService:
    """Builds the turn's system/user/definition prompts and vision image payload,
    and the shared history/trail fragments they compose from."""

    def __init__(self, mp: MessageProcessor) -> None:
        self.mp = mp

    def system_prompt(self) -> str:
        base = self._system_prompt_body()
        if plans(self.mp.config):
            loads = FindToolsAbility.NAME in self.mp.config.always_available
            base += _PLAN_FIRST + (_LOAD_WITH_PLAN if loads else "") + _KEEP_PLAN_CURRENT
        if self.mp.config.memory_seed and MemoryWrite.NAME in self.mp.config.always_available:
            base += _SAVING_MEMORIES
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
        config = self.mp.config
        if isinstance(config, UserConfig):
            return self._user_system_prompt()
        if isinstance(config, EAMPConfig):
            return self._external_agent_system_prompt()
        return config.system_prompt

    def user_definition(self) -> str:
        return UserSynthesisRow.latest_content() or _USER_DEFINITION_FALLBACK

    def user_prompt(self) -> str:
        channel = self._channel()
        if channel == _CHANNEL_USER:
            return self._user_prompt()
        if channel == _CHANNEL_SCHEDULE:
            return self._schedule_prompt()
        if channel == _CHANNEL_MEMORY_HYGIENE:
            return self._memory_hygiene_prompt()
        if channel == _CHANNEL_MEMORY_CONVERSION:
            return self._memory_conversion_prompt()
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
        if channel in (
            _CHANNEL_VISION,
            _CHANNEL_COMPACTION,
            _CHANNEL_USER_SYNTHESIS,
        ):
            return self.mp.raw_input
        raise UnroutedPromptChannel(channel)

    def memory_pointers(self) -> str:
        matches = MemoryRow.matches(self.mp.raw_input)
        if not matches:
            return ""
        lines = [
            f"#{match.id} ({match.happened_on}) {match.line} — "
            f"{', '.join(match.matched)}"
            for match in matches
        ]
        return f"\n\n{_MEMORY_POINTER_HEADER}\n" + "\n".join(lines)

    def image(self) -> dict[str, str] | None:
        meta = self.mp.metadata or {}
        path = meta.get("image_path")
        if not path:
            return None
        with open(cast("str", path), "rb") as fh:
            data = base64.b64encode(fh.read()).decode()
        return {"data": data, "mime_type": cast("str", meta.get("mime_type")) or "image/png"}

    def previous_messages(self, drop_oldest: int = 0) -> str:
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
        fold = TurnCompactionService.fold(self.mp)
        calls = fold.every
        cutoff = fold.cutoff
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
            parts.extend(self.joined_line(row) for row in joins[tid])

        called_tids = {call.transcript_id for call in calls}
        for tid in sorted(t for t in thinking if t not in called_tids and t not in joins):
            for trace in thinking[tid]:
                parts.append(f"[thinking]{trace}[end_thinking]")
            emitted.add(tid)
        pending = sorted(joins, reverse=True)
        for call in fold.carried:
            result = self.mp.tool_call_service.shown(call)
            tid = call.transcript_id
            while pending and pending[-1] < tid:
                joined_after(pending.pop())
            lead_in(tid)
            parts.append(f"[{call.tool_name}] {call.params} → {result}")
        while pending:
            joined_after(pending.pop())
        return "\n".join(parts)

    def joined_line(self, row: Transcript) -> str:
        return f"[{self._format_ts(row.created_at)}] {speaker(row) or 'user'}: {row.content}"

    def _channel(self) -> str:
        return self.mp.config.prompt_channel or self.mp.config.channel

    def _prev(self) -> str:
        try:
            return self.previous_messages()
        except Exception as exc:  # noqa: BLE001 — a history-render hiccup must not crash the turn
            logger.debug("[PromptService] previous_messages failed: %s", exc)
            return ""

    def _trail(self) -> str:
        try:
            return self.act_trail()
        except Exception as exc:  # noqa: BLE001 — a trail-render hiccup must not crash the turn
            logger.warning("[PromptService] act_trail failed: %s", exc, exc_info=True)
            return ""

    def _turn_compaction(self) -> str:
        if not self.mp.turn_compaction:
            return ""
        return _TURN_COMPACTION_FRAME.format(summary=self.mp.turn_compaction)

    def _task(self) -> str:
        mp = self.mp
        if mp.agent is not None and isinstance(mp.metadata.get("agent"), Agent):
            return first_turn(mp.agent, mp.raw_input)
        if mp.previous_turn_id is not None:
            return later_turn(mp.channel, mp.previous_turn_id, mp.raw_input)
        return chat_turn(cast("int | None", mp.metadata.get("tool_call_id")), mp.raw_input)

    def _user_system_prompt(self) -> str:
        try:
            voice_line = f"When responding; {personality_service.get_voice()}"
            prompt = f"{voice_line}\n\n{self.mp.config.system_prompt}"
            return prompt
        except Exception as exc:  # noqa: BLE001 — a prompt build hiccup must not crash the turn
            logger.warning("[PromptService] user system prompt build failed: %s", exc)
            return ""

    def _user_prompt(self) -> str:
        parts: list[str] = []

        user_def = self.user_definition()
        if user_def:
            parts.append(user_def)

        prev = self._prev()
        if prev:
            parts.append(f"## Previous Messages\n{prev}")

        parts.append("")

        work = self._turn_compaction()
        if work:
            parts.append(work)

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
        if _CONTENT_FIELD_PLACEHOLDER not in body:
            return body
        try:
            label = self.mp.provider_service.selected_provider().CONTENT_FIELD_LABEL
        except Exception:  # noqa: BLE001 — a missing/misconfigured provider must not crash the turn
            label = None
        return body.replace(_CONTENT_FIELD_PLACEHOLDER, label) if label else body

    def _schedule_prompt(self) -> str:
        parts: list[str] = []
        prev = self._prev()
        if prev:
            parts.append(f"## Previous Messages\n{prev}")
        work = self._turn_compaction()
        if work:
            parts.append(work)
        anchor = self.mp.transcript_service.anchor_row()
        label = speaker(anchor) if anchor is not None else None
        parts.append(f"[{self._input_stamp(anchor)}] {label or 'Scheduled task'}:\n{self._task()}")
        trail = self._trail()
        if trail:
            parts.append(trail)
        return "\n\n".join(parts)

    def _memory_hygiene_prompt(self) -> str:
        parts: list[str] = []
        prev = self._prev()
        if prev:
            parts.append(f"## Previous Messages\n{prev}")
        work = self._turn_compaction()
        if work:
            parts.append(work)
        parts.append(self.mp.raw_input)
        trail = self._trail()
        if trail:
            parts.append(trail)
        return "\n\n".join(parts)

    def _memory_conversion_prompt(self) -> str:
        return self.mp.raw_input

    def _thread_gist_prompt(self) -> str:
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

    def _delegate_prompt(self, heading: str) -> str:
        parts: list[str] = []
        prev = self._prev()
        if prev:
            parts.append(f"## Previous Messages\n{prev}")
        parts.append(f"[{self._input_stamp()}] {heading}:\n{self._task()}")
        trail = self._trail()
        if trail:
            parts.append(trail)
        return "\n\n".join(parts)

    def _web_browse_prompt(self) -> str:
        return self._delegate_prompt("Browsing goal")

    def _web_search_prompt(self) -> str:
        return self._delegate_prompt("Research query")

    def _pim_prompt(self) -> str:
        return self._delegate_prompt("Instruction")

    def _code_agent_prompt(self) -> str:
        return self._delegate_prompt("Task")

    def _external_agent_definition(self) -> str:
        config = cast("_ExternalAgentConfig", self.mp.config)
        return (
            f"The user is {config._agent_name}, an external agent. "
            f"This conversation is about: {config._project}."
        )

    def _external_agent_system_prompt(self) -> str:
        config = cast("_ExternalAgentConfig", self.mp.config)
        try:
            body = config.system_prompt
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

    def _input_stamp(self, anchor: Transcript | None = None) -> str:
        row = anchor if anchor is not None else self.mp.transcript_service.anchor_row()
        if row is not None:
            return self._format_ts(row.created_at)
        execution = self.mp.execution
        if execution is not None:
            return self._format_ts(execution.started_at)
        logger.warning("[PromptService] no input row and no execution to stamp the input line from")
        return _MISSING_TS_PLACEHOLDER

    def _format_ts(self, raw: str | None) -> str:
        if raw is None or not raw.strip():
            logger.warning("[PromptService] missing or blank timestamp")
            return _MISSING_TS_PLACEHOLDER
        formatted = TimeFormatterService.local(raw, _STAMP_FORMAT)
        if formatted is None:
            logger.warning("[PromptService] unparseable timestamp=%r", raw)
            return _MISSING_TS_PLACEHOLDER
        return formatted
