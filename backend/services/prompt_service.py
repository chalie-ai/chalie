from __future__ import annotations

import base64
import logging
import os
from collections.abc import Iterable
from typing import TYPE_CHECKING, cast

from abilities._delegate import replies_late, reply_follow_up
from abilities.artifact_agent import ArtifactAgentAbility
from abilities.bash import BashAbility
from abilities.browser_agent import BrowserAgentAbility
from abilities.code_agent import CodeAgentAbility
from abilities.edit_file import EditFileAbility
from abilities.find_tools import FindToolsAbility
from abilities.memory_write import MemoryWrite
from abilities.message_parent import chat_turn, first_turn
from abilities.pim_agent import PimAgentAbility
from abilities.plan import PlanAbility, plans
from abilities.read import ReadAbility
from abilities.search_files import SearchFilesAbility
from abilities.set_goal import SetGoalAbility
from abilities.skill import SkillAbility
from abilities.subtask_agent import SubtaskAgentAbility, speaker
from abilities.web_agent import WebAgentAbility
from configs.channels.user import UserConfig
from configs.enums.channels import Channel, delegate_type
from configs.enums.policy_channel import PolicyChannel
from exceptions import UnroutedPromptChannel
from models.agent import Agent
from models.memory import MemoryRow
from models.project import Project
from models.thread import Thread
from models.transcript import Transcript
from models.transcript_file import TranscriptFile
from models.transcript_thinking import TranscriptThinking
from models.user_synthesis import UserSynthesisRow
from services.attachment_store import AttachmentStore
from services.file_kind import FileKind
from services.file_size import human_size
from services.markup import PROMPT_TAGS
from services.personality.personality_service import personality_service
from services.text_extractor import EXTRACTORS, detect_mime_type
from services import skill_service
from services.locale_service import read_locale_fields
from services.time_formatter_service import TimeFormatterService
from services.turn_compaction_service import TurnCompactionService

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

logger = logging.getLogger(__name__)

_CHANNEL_USER = Channel.USER
_CHANNEL_SCHEDULE = Channel.SCHEDULE
_CHANNEL_THREAD_GIST = Channel.DELEGATE_THREAD_GIST
_CHANNEL_VISION = Channel.DELEGATE_VISION
_CHANNEL_BROWSER_AGENT = Channel.DELEGATE_BROWSER_AGENT
_CHANNEL_WEB_AGENT = Channel.DELEGATE_WEB_AGENT
_CHANNEL_PIM_AGENT = Channel.DELEGATE_PIM_AGENT
_CHANNEL_CODE_AGENT = Channel.DELEGATE_CODE_AGENT
_CHANNEL_ARTIFACT_AGENT = Channel.DELEGATE_ARTIFACT_AGENT
_CHANNEL_EXTERNAL_AGENT = "external_agent"
_CHANNEL_COMPACTION = Channel.COMPACTION
_CHANNEL_MEMORY_HYGIENE = Channel.MEMORY_HYGIENE
_CHANNEL_MEMORY_CONVERSION = Channel.MEMORY_CONVERSION
_CHANNEL_USER_SYNTHESIS = Channel.USER_SYNTHESIS
_CHANNEL_GOAL_CRITIC = Channel.GOAL_CRITIC
_CHANNEL_SKILL_KEYWORDS = Channel.SKILL_KEYWORDS
_CHANNEL_SKILL_DESCRIPTION = Channel.SKILL_DESCRIPTION
_CHANNEL_PROJECT_SUMMARY = Channel.DELEGATE_PROJECT_SUMMARY

_CONTENT_FIELD_PLACEHOLDER = "{{provider_content_field_name}}"
_MISSING_TS_PLACEHOLDER = "??? ????-??-?? ??:??"

_STAMP_FORMAT = "%a %Y-%m-%d %H:%M"

_ATTACHMENTS_HEADER = "The user attached these files:"

_MEMORY_POINTER_HEADER = (
    "Memories whose keywords appear in this message "
    "(memory_read opens one, memory_search finds more):"
)

_SKILL_POINTER_HEADER = (
    "## Related Skills\n"
    "These skills match keywords the user used in their message. "
    f"Use the {SkillAbility.NAME} tool to read them if they are aligned with the user's request."
)

_OFFER_SKILL = (
    "\n\nWhen the user gives you a task with many steps or explains a workflow of how "
    "you should do things, offer them to save it as a skill."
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
_SET_GOAL = (
    "\n\nWhen the user specifies a goal for you to meet, set it as a goal "
    f"using the `{SetGoalAbility.NAME}` tool."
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
    f"`{CodeAgentAbility.NAME}` for coding, `{ArtifactAgentAbility.NAME}` for a page to show the user, "
    f"`{BrowserAgentAbility.NAME}` for working a website, "
    f"`{WebAgentAbility.NAME}` for research on the web, `{PimAgentAbility.NAME}` for email, "
    f"calendar and contacts, `{SubtaskAgentAbility.NAME}` for anything else. Load it with "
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

────────────────────────────────"""
)

_PLAIN_TEXT_REPLY = "\n\nReply with plain text, no markdown, formatting of any kind."

_SHELL_FILE_HINT = (
    "\n\nYou may use your "
    f"{BashAbility.NAME} tool to quickly find files, keywords with `grep`, `glob`, etc.. "
    "or make small edits with `sed` or similar instead of relying on "
    f"{ReadAbility.NAME}/{EditFileAbility.NAME}/{SearchFilesAbility.NAME}."
)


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
        base += self._goal_section()
        if self.mp.config.memory_seed and MemoryWrite.NAME in self.mp.config.always_available:
            base += _SAVING_MEMORIES
        if replies_late(self.mp.config.type()):
            base += _KEEPING_THE_CHAT_MOVING
        if self._can_call_bash():
            base += _SHELL_FILE_HINT
        if self.mp.config.always_available and self.mp.config.CAN_ASK:
            base += _OFFER_SKILL
        if self.mp.config.RENDERS_HTML:
            subagent = delegate_type(self.mp.config.channel) is not None
            base += _PLAIN_TEXT_REPLY if subagent else _RESPONSE_FORMAT
        if locale := self.locale_line(self.mp.config.user_id):
            base += f"\n\n{locale}"
        if project_section := self._project_section():
            base += project_section
        if prompt_close := self.mp.config.prompt_close:
            base += f"\n\n{prompt_close}"
        return self._substitute_content_field(base)

    def _goal_section(self) -> str:
        config = self.mp.config
        if config.channel == Channel.USER and FindToolsAbility.NAME in config.always_available:
            return _SET_GOAL
        return ""

    def _can_call_bash(self) -> bool:
        config = self.mp.config
        return BashAbility.NAME in config.always_available or (
            FindToolsAbility.NAME in config.always_available
            and config.policy_channel is not PolicyChannel.EXTERNAL_AGENT
        )

    @staticmethod
    def locale_line(user_id: int) -> str:
        fields = read_locale_fields(user_id)
        clauses: list[str] = []
        if locale := fields.get("locale"):
            clauses.append(f"use the locale {locale}")
        if language := fields.get("language"):
            clauses.append(f"prefer {language}")
        if currency := fields.get("currency"):
            clauses.append(f"use the currency {currency}")
        if not clauses:
            return ""
        if len(clauses) == 1:
            joined = clauses[0]
        elif len(clauses) == 2:
            joined = f"{clauses[0]} and {clauses[1]}"
        else:
            joined = f"{clauses[0]}, {clauses[1]} and {clauses[2]}"
        return f"They {joined}. Use this information to better tailor your response."

    def _system_prompt_body(self) -> str:
        config = self.mp.config
        if isinstance(config, UserConfig):
            return self._user_system_prompt()
        return config.system_prompt

    def user_prompt(self) -> str:
        channel = self._channel()
        if channel in (_CHANNEL_USER, _CHANNEL_BROWSER_AGENT, _CHANNEL_WEB_AGENT, _CHANNEL_PIM_AGENT, _CHANNEL_CODE_AGENT, _CHANNEL_ARTIFACT_AGENT):
            return self._chat_prompt(UserSynthesisRow.latest_content(self.mp.config.user_id))
        if channel == _CHANNEL_SCHEDULE:
            return self._schedule_prompt()
        if channel == _CHANNEL_MEMORY_HYGIENE:
            return self._memory_hygiene_prompt()
        if channel == _CHANNEL_MEMORY_CONVERSION:
            return self._memory_conversion_prompt()
        if channel == _CHANNEL_THREAD_GIST:
            return self._thread_gist_prompt()
        if channel == _CHANNEL_EXTERNAL_AGENT:
            return self._chat_prompt("")
        if channel in (
            _CHANNEL_VISION,
            _CHANNEL_COMPACTION,
            _CHANNEL_USER_SYNTHESIS,
            _CHANNEL_GOAL_CRITIC,
            _CHANNEL_SKILL_KEYWORDS,
            _CHANNEL_SKILL_DESCRIPTION,
            _CHANNEL_PROJECT_SUMMARY,
        ):
            return self.mp.raw_input
        raise UnroutedPromptChannel(channel)

    def memory_pointers(self) -> str:
        matches = MemoryRow.matches(self.mp.config.user_id, self.mp.raw_input)
        if not matches:
            return ""
        lines = [
            f"#{match.id} ({match.happened_on}) {match.line} — "
            f"{', '.join(match.matched)}"
            for match in matches
        ]
        return f"\n\n{_MEMORY_POINTER_HEADER}\n" + "\n".join(lines)

    def skill_pointers(self) -> str:
        found = skill_service.matches(self.mp.raw_input)
        if not found:
            return ""
        lines = [
            f"- `{match.skill.name}`: `{summary}`" if (summary := match.skill.summary()) else f"- `{match.skill.name}`"
            for match in found
        ]
        return f"\n\n{_SKILL_POINTER_HEADER}\n\n" + "\n".join(lines)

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
        paths_by_id = self._attachment_paths([cast("int", row.id) for row in rows])
        lines: list[str] = []
        for row in rows:
            fields = row.to_dict()
            raw_role = cast("str", fields.get("role") or "unknown")
            content = cast("str", fields.get("content") or "").replace("\n", " ").strip()
            ts = self._format_ts(cast("str | None", fields.get("created_at")))
            role_label = speaker(row) or ("Assistant" if raw_role == "assistant" else raw_role)
            block = self.attachment_block(paths_by_id.get(cast("int", row.id), []))
            lines.append(f"[{ts}] {role_label}: {content}{block}")
        return "\n".join(lines)

    def _attachment_paths(self, transcript_ids: list[int]) -> dict[int, list[str]]:
        by_id: dict[int, list[str]] = {}
        for tid, links in TranscriptFile.links_by_transcript(transcript_ids).items():
            for link in links:
                try:
                    path = AttachmentStore.locate(link)[0]
                except ValueError:
                    logger.warning("[PromptService] attachment link does not resolve: %s", link)
                    continue
                by_id.setdefault(tid, []).append(path)
        return by_id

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
            logger.warning("[PromptService] previous_messages failed: %s", exc, exc_info=True)
            return ""

    def _trail(self) -> str:
        try:
            return self.act_trail()
        except Exception as exc:  # noqa: BLE001 — a trail-render hiccup must not crash the turn
            logger.warning("[PromptService] act_trail failed: %s", exc, exc_info=True)
            return ""

    def _task(self) -> str:
        mp = self.mp
        if mp.agent is not None and isinstance(mp.metadata.get("agent"), Agent):
            return first_turn(mp.agent, mp.raw_input)
        return chat_turn(cast("int | None", mp.metadata.get("tool_call_id")), mp.raw_input)

    def _project_section(self) -> str:
        config = self.mp.config
        thread = Thread.owned(config.channel, self.mp.turn_id, config.user_id)
        if thread is None or thread.project_id is None:
            return ""
        project = Project.owned(thread.project_id, config.user_id)
        if project is None:
            return ""
        summary = project.summary.strip()
        if not summary:
            return ""
        return f"\n\n## Project: {project.name}\n\n{summary}"

    def _user_system_prompt(self) -> str:
        try:
            user_id = self.mp.config.user_id
            voice_line = f"When responding; {personality_service.get_voice(user_id)}"
            return f"{voice_line}\n\n{self.mp.config.system_prompt}"
        except Exception as exc:  # noqa: BLE001
            logger.warning("[PromptService] user system prompt build failed: %s", exc)
            return ""

    def _chat_prompt(self, profile: str) -> str:
        parts: list[str] = []

        if profile:
            parts.append(profile)

        prev = self._prev()
        if prev:
            parts.append(f"## Previous Messages\n{prev}")

        parts.append("")

        anchor = self.mp.transcript_service.anchor_row()
        response_id = cast("int | None", self.mp.metadata.get("response_id"))
        label, follow_up = (
            (speaker(anchor), reply_follow_up(anchor, response_id))
            if anchor is not None else (None, "")
        )
        parts.append(f"[{self._input_stamp(anchor)}] {label or 'user'}: {self._task()}{follow_up}")

        trail = self._trail()
        if trail:
            parts.append(trail)

        return "\n".join(parts)

    def attachment_block(self, paths: Iterable[str]) -> str:
        lines: list[str] = []
        for path in paths:
            if not os.path.exists(path):
                continue
            try:
                kind = FileKind.of(path).kind
                if kind in ("image", "pdf"):
                    continue
                if kind == "text":
                    shape = "text"
                elif detect_mime_type(path) in EXTRACTORS:
                    shape = "document"
                else:
                    shape = "binary"
                size = human_size(os.path.getsize(path))
            except OSError as exc:
                logger.warning("[PromptService] attachment not readable: %s (%s)", path, exc)
                continue
            lines.append(f"- {path} ({shape}, {size})")
        if not lines:
            return ""
        return f"\n\n{_ATTACHMENTS_HEADER}\n" + "\n".join(lines)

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
        opening = Transcript.opening_row(trigger_channel, trigger_turn_id)
        if opening is None:
            return ""
        lines = ["# User Message Prompt", "## Opening Message"]
        ts = self._format_ts(cast("str | None", opening.get("created_at")))
        content = cast("str", opening.get("content") or "").replace("\n", " ").strip()
        lines.append(f"[{ts}] {content}")
        paths = TranscriptFile.filter("transcript_id", opening["id"]).pluck("path")
        names = [os.path.basename(str(path)) for path in paths]
        if names:
            lines.append("## Attached Files: " + ", ".join(names))
        return "\n".join(lines)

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
        formatted = TimeFormatterService.local(raw, self.mp.config.user_id, _STAMP_FORMAT)
        if formatted is None:
            logger.warning("[PromptService] unparseable timestamp=%r", raw)
            return _MISSING_TS_PLACEHOLDER
        return formatted
