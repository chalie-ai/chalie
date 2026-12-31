import json
import logging
import threading
from collections.abc import Callable
from typing import cast

from abilities.archive_thread import ArchiveThreadAbility
from abilities.artifact_agent import ArtifactAgentAbility
from abilities.artifact_share import ArtifactShareAbility
from abilities.browser import BrowserAbility
from abilities.create_project import CreateProjectAbility
from abilities.create_thread import CreateThreadAbility
from abilities.fork_thread import ForkThreadAbility
from abilities.goal_critic import GoalCriticAbility
from abilities.goal_status import GoalStatusAbility
from abilities.goals import GoalsAbility
from abilities.list_threads import ListThreadsAbility
from abilities.memory_delete import MemoryDelete
from abilities.memory_read import MemoryRead
from abilities.memory_search import MemorySearch
from abilities.memory_write import MemoryWrite
from abilities.message_thread import MessageThreadAbility
from abilities.question import QuestionAbility
from abilities.rename_thread import RenameThreadAbility
from abilities.restore_thread import RestoreThreadAbility
from abilities.search import SearchAbility
from abilities.set_goal import SetGoalAbility
from abilities.set_thread_project import SetThreadProjectAbility
from abilities.thread_compaction import ThreadCompaction
from abilities.turn_compaction import TurnCompaction
from configs.enums.policy_channel import PolicyChannel
from contracts.constants.auth import MASTER_USER_ID
from models.policy import Policy
from models.policy_blocked_log import PolicyBlockedLog
from models.user import User
from services.ask_user import AskReply, AskUser, Origin, PermissionAsk
from services.local_settings_service import LocalSettingsService
from services.time_utils import utc_now

logger = logging.getLogger(__name__)

CHANNEL = PolicyChannel
VALID_CHANNELS = {c.value for c in CHANNEL}
VALID_SETTINGS = {"internal", "allow", "ask", "deny"}

INTERNAL = frozenset({
    ArchiveThreadAbility.NAME, ArtifactAgentAbility.NAME, ArtifactShareAbility.NAME, "agent_status", BrowserAbility.NAME, "browser_agent", "chalie_docs",
    ThreadCompaction.NAME, "code_agent", CreateProjectAbility.NAME, CreateThreadAbility.NAME,
    "find_tools", ForkThreadAbility.NAME, GoalCriticAbility.NAME, GoalStatusAbility.NAME, GoalsAbility.NAME, "image_preview", "list_agents", ListThreadsAbility.NAME,
    "mcp_tools", MemoryDelete.NAME, MemoryRead.NAME, MemorySearch.NAME, MemoryWrite.NAME,
    "message_parent", "message_subagent", MessageThreadAbility.NAME,
    "pim_agent", "plan", QuestionAbility.NAME, "read",
    RenameThreadAbility.NAME, RestoreThreadAbility.NAME, "review_tool_calls", "review_transcript",
    "save_synthesis", SearchAbility.NAME, SetGoalAbility.NAME, SetThreadProjectAbility.NAME, "stop_subagent", "subtask_agent", TurnCompaction.NAME,
    "web_fetch",
})

WAITING_ON_USER = frozenset({
    f"{BrowserAbility.NAME}.handoff", QuestionAbility.NAME,
})

_BLOCK = "The {permission} action is not allowed. Do NOT retry."

_GATE_POLL_SECONDS = 0.25


class PolicyManager:

    def authorize(
        self,
        user_id: int,
        channel: PolicyChannel,
        permission: str,
        callback: Callable[[], str],
        can_ask: bool,
        error: str = _BLOCK,
        should_stop: "Callable[[], bool] | None" = None,
        origin: dict[str, object] | None = None,
        summary: str = "",
    ) -> str:
        if not can_ask and permission in WAITING_ON_USER:
            return error.format(permission=permission)
        if permission.split(".", 1)[0] in INTERNAL:
            return callback()
        if not LocalSettingsService.enabled(LocalSettingsService.PERMISSIONS):
            return callback()
        setting = Policy.get_or_create_default(user_id, channel.value, permission)
        if setting in ("internal", "allow"):
            return callback()
        asked = setting == "ask" and can_ask
        if asked and self._ask_user(permission, channel.value, origin, summary, should_stop):
            return callback()
        if should_stop is None or not should_stop():
            self._log_blocked(user_id, channel.value, permission, "user_denied" if asked else setting)
        return error.format(permission=permission)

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

    def _log_blocked(self, user_id: int, channel: str, permission: str, reason: str) -> None:
        PolicyBlockedLog.log_blocked(
            user_id=user_id,
            action_id=permission,
            context=channel,
            reason=reason,
            created_at=utc_now().isoformat(),
        )

    def get_all(self, user_id: int) -> list[dict[str, str]]:
        rows = (
            Policy.filter("user_id", user_id)
            .filter("setting", "internal", "!=")
            .order_by("channel, permission")
            .select("channel", "permission", "setting")
        )
        return [{k: str(v) for k, v in row.items()} for row in rows]

    def upsert(self, user_id: int, channel: str, permission: str, setting: str) -> int:
        if channel not in VALID_CHANNELS or setting not in VALID_SETTINGS:
            return 0
        if permission.split(".", 1)[0] in INTERNAL:
            return 0
        return Policy.upsert(user_id, channel, permission, setting)

    def get_blocked_log(self, user_id: int, limit: int = 50) -> list[dict[str, str]]:
        rows = (
            PolicyBlockedLog.filter("user_id", user_id)
            .order_by("created_at DESC")
            .limit(limit)
            .select("action_id", "context", "reason", "created_at")
        )
        return [{k: str(v) for k, v in row.items()} for row in rows]

    def clear_blocked_log(self, user_id: int) -> int:
        return PolicyBlockedLog.clear_all(user_id)

    def _load_seed(self) -> list[dict[str, str]]:
        from services.file_mapper_service import FileMapperService
        with open(FileMapperService.get_policy_defaults_path()) as f:
            return cast(list[dict[str, str]], json.load(f))

    def _seed_user(self, user_id: int, seed: list[dict[str, str]]) -> int:
        inserted = 0
        for r in seed:
            if r["channel"] == CHANNEL.EXTERNAL_AGENT.value and user_id != MASTER_USER_ID:
                continue
            inserted += Policy.insert_or_ignore(user_id, r["channel"], r["permission"], r["setting"])
        return inserted

    def apply_seed(self) -> int:
        seed = self._load_seed()
        seed_permissions = {r["permission"] for r in seed}
        inserted = 0
        for user in User.ordered():
            account_id = cast(int, user.id)
            inserted += self._seed_user(account_id, seed)
            reaped = Policy.delete_unseeded(account_id, seed_permissions)
            if reaped:
                logger.info("[PolicyManager] reaped %d stale policy rows for account %d", reaped, account_id)
        return inserted

    def seed_account(self, user_id: int) -> int:
        return self._seed_user(user_id, self._load_seed())

    def reset_to_defaults(self, user_id: int) -> int:
        Policy.clear_all(user_id)
        return self.seed_account(user_id)
