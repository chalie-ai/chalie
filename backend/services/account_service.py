from __future__ import annotations

import re
import secrets
import shutil
import string
import time
from collections.abc import Callable
from datetime import date

from contracts.constants.auth import MASTER_USER_ID
from exceptions import ConflictError
from models.data_graph import DataGraphRow
from models.user import User
from services.attachment_store import AttachmentStore
from services.auth_token_service import AuthTokenService
from services.database import Database
from services.file_mapper_service import FileMapperService
from services.locale_service import local_now
from services.scheduler_service import delete_scheduled_item
from services.thread_archive_service import ThreadArchiveService
from services.thread_delete_service import ThreadDeleteService
from services.vault_service import get_vault_service
from services.websocket import Websocket
from werkzeug.security import check_password_hash, generate_password_hash


_PNG_MAGIC = b"\x89PNG\r\n\x1a\n"
_MAX_AVATAR_BYTES = 1024 * 1024


class UsernameTaken(ValueError):
    """The requested username is already owned by another account."""


def _working_guard(username: str) -> Callable[[str, int], None]:
    def guard(channel: str, turn_id: int) -> None:
        if ThreadArchiveService.refusal(channel, turn_id, "Delete") is not None:
            raise ConflictError(f"{username} has a thread that is still working")

    return guard


class AccountService:
    """Account lifecycle: create, edit, password rotation, active flag, delete."""

    _LOWER = string.ascii_lowercase
    _UPPER = string.ascii_uppercase
    _DIGITS = string.digits
    _PRESET_AVATAR = re.compile(r"a(?:[0-9]|1[01])\Z")
    _UPLOADED_AVATAR = re.compile(r"u[0-9]+\Z")

    @staticmethod
    def generate_password() -> str:
        pool = AccountService._LOWER + AccountService._UPPER + AccountService._DIGITS
        seeds = (
            secrets.choice(AccountService._LOWER),
            secrets.choice(AccountService._UPPER),
            secrets.choice(AccountService._DIGITS),
            secrets.choice(pool),
        )
        groups = [
            seed + "".join(secrets.choice(pool) for _ in range(3))
            for seed in seeds
        ]
        return "-".join(groups)

    @staticmethod
    def _validate_profile(gender: str | None, dob: str | None, avatar: str | None, today: date) -> None:
        if gender is not None and gender not in ("male", "female"):
            raise ValueError(f"invalid gender '{gender}'")
        if dob is not None and date.fromisoformat(dob) > today:
            raise ValueError("dob cannot be in the future")
        if avatar is not None and not (
            AccountService._PRESET_AVATAR.fullmatch(avatar)
            or AccountService._UPLOADED_AVATAR.fullmatch(avatar)
        ):
            raise ValueError(f"invalid avatar '{avatar}'")

    @staticmethod
    def create(
        created_by: int,
        username: str,
        name: str | None = None,
        gender: str | None = None,
        dob: str | None = None,
        avatar: str | None = None,
    ) -> tuple[User, str]:
        AccountService._validate_profile(gender, dob, avatar, local_now(created_by).date())
        username = username.strip()
        if not username:
            raise ValueError("username is required")
        if User.by_username(username) is not None:
            raise UsernameTaken(f"username '{username}' is already taken")
        password = AccountService.generate_password()
        password_hash = generate_password_hash(password)
        cleaned_name = name.strip() if name else None
        user_id = User.create(
            username, password_hash, cleaned_name, avatar or User.random_avatar()
        )
        User.update(user_id, gender=gender, dob=dob)
        user = User.get(user_id)
        if user is None:
            raise RuntimeError(f"User {user_id} vanished right after create")
        get_vault_service().add_wrap(user_id, password)
        from services.account_provider_service import AccountProviderService  # noqa: PLC0415
        from services.policy_manager import PolicyManager  # noqa: PLC0415
        AccountProviderService().seed_account(user_id)
        PolicyManager().seed_account(user_id)
        return user, password

    @staticmethod
    def edit(
        user_id: int,
        username: str,
        name: str | None,
        gender: str | None,
        dob: str | None,
        avatar: str,
        theme: str | None = None,
    ) -> None:
        AccountService._validate_profile(gender, dob, avatar, local_now(user_id).date())
        if avatar is not None and AccountService._UPLOADED_AVATAR.fullmatch(avatar):
            if not FileMapperService.get_avatar_path(user_id, avatar).is_file():
                raise ValueError("no uploaded picture")
        username = username.strip()
        if not username:
            raise ValueError("username is required")
        existing = User.by_username(username)
        if existing is not None and existing.id != user_id:
            raise UsernameTaken(f"username '{username}' is already taken")
        fields = {
            "username": username,
            "name": name,
            "gender": gender,
            "dob": dob,
            "avatar": avatar,
        }
        if theme is not None:
            fields["theme"] = theme
        User.update(user_id, **fields)

    @staticmethod
    def change_password(user_id: int, current: str, new: str) -> None:
        user = User.get(user_id)
        if user is None:
            raise ValueError("account not found")
        if not check_password_hash(user.password_hash, current):
            raise ValueError("current password is wrong")
        if len(new) < 8:
            raise ValueError("new password must be at least 8 characters")
        User.set_password_hash(user_id, generate_password_hash(new))
        get_vault_service().add_wrap(user_id, new)

    @staticmethod
    def save_avatar(user_id: int, data: bytes) -> str:
        if not data.startswith(_PNG_MAGIC):
            raise ValueError("only PNG uploads are accepted")
        if len(data) > _MAX_AVATAR_BYTES:
            raise ValueError(f"avatar must be {_MAX_AVATAR_BYTES // (1024 * 1024)} MiB or smaller")
        folder = FileMapperService.get_avatar_dir(user_id)
        folder.mkdir(parents=True, exist_ok=True)
        token = int(time.time() * 1000)
        while FileMapperService.get_avatar_path(user_id, f"u{token}").exists():
            token += 1
        avatar = f"u{token}"
        FileMapperService.get_avatar_path(user_id, avatar).write_bytes(data)
        User.update(user_id, avatar=avatar)
        return avatar

    @staticmethod
    def uploaded_avatars(user_id: int) -> list[str]:
        folder = FileMapperService.get_avatar_dir(user_id)
        if not folder.is_dir():
            return []
        tokens = [path.stem for path in folder.glob("u[0-9]*.png")]
        return sorted(tokens, key=lambda token: int(token[1:]), reverse=True)

    @staticmethod
    def regenerate_password(user_id: int) -> str:
        password = AccountService.generate_password()
        User.set_password_hash(user_id, generate_password_hash(password))
        get_vault_service().add_wrap(user_id, password)
        AuthTokenService().end_user(user_id)
        Websocket.disconnect_user(user_id)
        return password

    @staticmethod
    def set_active(user_id: int, active: bool) -> None:
        from capabilities import connect_account, drop_capabilities  # noqa: PLC0415

        if user_id == MASTER_USER_ID:
            raise ValueError("the master account cannot be deactivated or reactivated")
        User.update(user_id, active=int(active))
        if active:
            connect_account(user_id)
        else:
            drop_capabilities(user_id)
            AuthTokenService().end_user(user_id)
            Websocket.disconnect_user(user_id)

    @staticmethod
    def delete(user_id: int) -> None:
        if user_id == MASTER_USER_ID:
            raise ValueError("the master account cannot be deleted")
        user = User.get(user_id)
        guard = _working_guard(user.username if user is not None else str(user_id))
        thread_row_ids: list[int] = []
        with Database.transaction() as conn:
            threads = [
                (str(row[0]), int(row[1]))
                for row in conn.execute(
                    "SELECT channel, turn_id FROM threads WHERE user_id = ?", (user_id,)
                ).fetchall()
            ]
            for channel, turn_id in threads:
                thread_row_ids.extend(ThreadDeleteService.remove(channel, turn_id, user_id, guard))
            item_ids = [
                int(row[0])
                for row in conn.execute(
                    "SELECT id FROM scheduled_items WHERE user_id = ?", (user_id,)
                ).fetchall()
            ]
            for item_id in item_ids:
                delete_scheduled_item(item_id, user_id)
            conn.execute(
                "DELETE FROM list_items WHERE list_id IN "
                "(SELECT id FROM lists WHERE user_id = ?)",
                (user_id,),
            )
            conn.execute("DELETE FROM lists WHERE user_id = ?", (user_id,))
            conn.execute(
                "DELETE FROM memory_keywords WHERE memory_id IN "
                "(SELECT id FROM memories WHERE user_id = ?)",
                (user_id,),
            )
            conn.execute(
                "DELETE FROM memory_links WHERE from_id IN "
                "(SELECT id FROM memories WHERE user_id = ?) OR to_id IN "
                "(SELECT id FROM memories WHERE user_id = ?)",
                (user_id, user_id),
            )
            conn.execute("DELETE FROM memories WHERE user_id = ?", (user_id,))
            graph_rows = conn.execute(
                "SELECT id, key, value, kind FROM data_graph WHERE user_id = ?",
                (user_id,),
            ).fetchall()
            conn.execute(
                "DELETE FROM data_graph_edges WHERE from_id IN "
                "(SELECT id FROM data_graph WHERE user_id = ?) OR to_id IN "
                "(SELECT id FROM data_graph WHERE user_id = ?)",
                (user_id, user_id),
            )
            for row in graph_rows:
                DataGraphRow._purge_search_index(
                    conn,
                    int(row[0]),
                    {
                        "key": str(row[1]),
                        "value": None if row[2] is None else str(row[2]),
                        "kind": str(row[3]),
                    },
                )
                conn.execute("DELETE FROM data_graph WHERE id = ?", (int(row[0]),))
            for table in (
                "projects",
                "user_synthesis",
                "account_providers",
                "policy",
                "policy_blocked_log",
                "tool_configs",
                "llm_call_log",
            ):
                conn.execute(f"DELETE FROM {table} WHERE user_id = ?", (user_id,))
        AttachmentStore.remove_thread_folders(thread_row_ids)
        from capabilities import drop_capabilities  # noqa: PLC0415

        AuthTokenService().end_user(user_id)
        Websocket.disconnect_user(user_id)
        drop_capabilities(user_id)
        get_vault_service().drop_wrap(user_id)
        shutil.rmtree(FileMapperService.get_avatar_dir(user_id), ignore_errors=True)
        User.remove(user_id)