import json
import logging
import threading
from collections.abc import Callable
from typing import cast

from abilities.artifact_agent import ArtifactAgentAbility
from abilities.artifact_share import ArtifactShareAbility
from abilities.list_threads import ListThreadsAbility
from abilities.memory_delete import MemoryDelete
from abilities.memory_read import MemoryRead
from abilities.memory_search import MemorySearch
from abilities.memory_write import MemoryWrite
from abilities.message_thread import MessageThreadAbility
from abilities.question import QuestionAbility
from abilities.thread_compaction import ThreadCompaction
from abilities.turn_compaction import TurnCompaction
from configs.enums.policy_channel import PolicyChannel
from models.policy import Policy
from models.policy_blocked_log import PolicyBlockedLog
from services.ask_user import AskReply, AskUser, Origin, PermissionAsk
from services.time_utils import utc_now

logger = logging.getLogger(__name__)

CHANNEL = PolicyChannel
VALID_CHANNELS = {c.value for c in CHANNEL}
VALID_SETTINGS = {"internal", "allow", "ask", "deny"}

INTERNAL = frozenset({
    ArtifactAgentAbility.NAME, ArtifactShareAbility.NAME, "agent_status", "browser", "browser_agent", "chalie_docs", ThreadCompaction.NAME, "code_agent",
    "find_tools", "image_preview", "list_agents", ListThreadsAbility.NAME,
    "mcp_tools", MemoryDelete.NAME, MemoryRead.NAME, MemorySearch.NAME, MemoryWrite.NAME,
    "message_parent", "message_subagent", MessageThreadAbility.NAME,
    "news", "pim_agent", "plan", QuestionAbility.NAME, "read",
    "review_tool_calls", "review_transcript",
    "save_synthesis", "search", "stop_subagent", "subtask_agent", TurnCompaction.NAME,
    "web_fetch", "web_agent",
})

_BLOCK = "The {permission} action is not allowed. Do NOT retry."

_GATE_POLL_SECONDS = 0.25


class PolicyManager:

    def authorize(
        self,
        channel: PolicyChannel,
        permission: str,
        callback: Callable[[], str],
        error: str = _BLOCK,
        should_stop: "Callable[[], bool] | None" = None,
        origin: dict[str, object] | None = None,
        summary: str = "",
    ) -> str:
        if permission.split(".", 1)[0] in INTERNAL:
            return callback()
        setting = Policy.get_or_create_default(channel.value, permission)
        if setting in ("internal", "allow"):
            return callback()
        if setting == "ask" and self._ask_user(permission, channel.value, origin, summary, should_stop):
            return callback()
        if should_stop is None or not should_stop():
            self._log_blocked(channel.value, permission, setting if setting == "deny" else "user_denied")
        return error.format(permission=permission)

    def _setting(self, channel: str, permission: str) -> str:
        return Policy.get_or_create_default(channel, permission)

    def _ask_user(
        self,
        permission: str,
        channel: str,
        origin: dict[str, object] | None,
        summary: str,
        should_stop: "Callable[[], bool] | None" = None,
    ) -> bool:
        done = threading.Event()
        outcome: dict[str, bool] = {}

        def on_reply(reply: AskReply) -> None:
            outcome["allowed"] = reply.answered and reply.value is True
            done.set()

        ask = PermissionAsk(
            action_id=permission,
            summary=summary,
            origin=None if origin is None else Origin.model_validate(origin),
        )
        ask_id = AskUser.permission(ask, on_reply)
        logger.info(
            "[PolicyManager] ask parked: ask_id=%s permission=%s channel=%s origin=%s",
            ask_id, permission, channel, origin,
        )
        try:
            while not done.wait(_GATE_POLL_SECONDS):
                if should_stop is not None and should_stop():
                    AskUser.cancel(ask_id)
        finally:
            AskUser.cancel(ask_id)
        return outcome["allowed"]

    def _log_blocked(self, channel: str, permission: str, reason: str) -> None:
        PolicyBlockedLog.log_blocked(
            action_id=permission,
            context=channel,
            reason=reason,
            created_at=utc_now().isoformat(),
        )

    def get_all(self) -> list[dict[str, str]]:
        rows = (
            Policy.filter("setting", "internal", "!=")
            .order_by("channel, permission")
            .select("channel", "permission", "setting")
        )
        return [{k: str(v) for k, v in row.items()} for row in rows]

    def upsert(self, channel: str, permission: str, setting: str) -> int:
        if channel not in VALID_CHANNELS or setting not in VALID_SETTINGS:
            return 0
        if permission.split(".", 1)[0] in INTERNAL:
            return 0
        return Policy.upsert(channel, permission, setting)

    def get_blocked_log(self, limit: int = 50) -> list[dict[str, str]]:
        rows = (
            PolicyBlockedLog.order_by("created_at DESC")
            .limit(limit)
            .select("action_id", "context", "reason", "created_at")
        )
        return [{k: str(v) for k, v in row.items()} for row in rows]

    def clear_blocked_log(self) -> int:
        return PolicyBlockedLog.clear_all()

    def apply_seed(self) -> int:
        from services.file_mapper_service import FileMapperService
        with open(FileMapperService.get_policy_defaults_path()) as f:
            seed = cast(list[dict[str, str]], json.load(f))
        inserted = 0
        for r in seed:
            inserted += Policy.insert_or_ignore(r["channel"], r["permission"], r["setting"])
        seed_permissions = {r["permission"] for r in seed}
        reaped = Policy.delete_unseeded(seed_permissions)
        if reaped:
            logger.info("[PolicyManager] reaped %d stale policy rows", reaped)
        return inserted

    def reset_to_defaults(self) -> int:
        Policy.clear_all()
        return self.apply_seed()
