from __future__ import annotations

import secrets
from datetime import date
from typing import ClassVar

from contracts.constants.auth import MASTER_USER_ID
from models.model import Model


class User(Model):
    """One ``users`` row: an account; the master is always id 1."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id", "username", "password_hash", "active", "name", "gender",
        "dob", "avatar", "personality", "theme", "timezone", "created_at",
    )

    _AVATAR_PRESETS: ClassVar[tuple[str, ...]] = tuple(f"a{index}" for index in range(12))

    _UPDATABLE_COLUMNS: ClassVar[frozenset[str]] = frozenset(
        ("username", "name", "gender", "dob", "avatar", "personality", "active", "theme", "timezone")
    )

    @classmethod
    def get_table(cls) -> str:
        return "users"

    username: str
    password_hash: str
    active: int
    name: str | None
    gender: str | None
    dob: str | None
    avatar: str
    personality: str | None
    theme: str
    timezone: str | None
    created_at: str | None

    @property
    def is_master(self) -> bool:
        return self.id == MASTER_USER_ID

    @classmethod
    def random_avatar(cls) -> str:
        return secrets.choice(cls._AVATAR_PRESETS)

    @classmethod
    def by_username(cls, username: str) -> User | None:
        row = cls._bound_connection().execute(
            "SELECT * FROM users WHERE username = ? COLLATE NOCASE", (username,)
        ).fetchone()
        return cls.hydrate(row) if row is not None else None

    @classmethod
    def ordered(cls) -> list[User]:
        rows = cls._bound_connection().execute(
            "SELECT * FROM users ORDER BY (id = ?) DESC, created_at", (MASTER_USER_ID,)
        ).fetchall()
        return [cls.hydrate(row) for row in rows]

    @classmethod
    def create(cls, username: str, password_hash: str, name: str | None, avatar: str) -> int:
        cursor = cls._bound_connection().execute(
            "INSERT INTO users (username, password_hash, name, avatar) VALUES (?, ?, ?, ?)",
            (username, password_hash, name, avatar),
        )
        return int(cursor.lastrowid or 0)

    @classmethod
    def update(cls, user_id: int, **fields: object) -> int:
        updates = {
            name: value
            for name, value in fields.items()
            if name in cls._UPDATABLE_COLUMNS
        }
        if not updates:
            return 0
        assignments = ", ".join(f"{name} = ?" for name in updates)
        cursor = cls._bound_connection().execute(
            f"UPDATE users SET {assignments} WHERE id = ?",
            [*updates.values(), user_id],
        )
        return cursor.rowcount

    @classmethod
    def set_password_hash(cls, user_id: int, password_hash: str) -> int:
        cursor = cls._bound_connection().execute(
            "UPDATE users SET password_hash = ? WHERE id = ?",
            (password_hash, user_id),
        )
        return cursor.rowcount

    @classmethod
    def remove(cls, user_id: int) -> int:
        cursor = cls._bound_connection().execute(
            "DELETE FROM users WHERE id = ?", (user_id,)
        )
        return cursor.rowcount

    @classmethod
    def introduction(cls, user_id: int, today: date) -> str | None:
        user = cls.get(user_id)
        if user is None:
            return None
        name = (user.name or "").strip()
        age = user._age(today)
        pronoun = {"female": "she", "male": "he"}.get(user.gender or "")
        if name and age is not None:
            tail = f"and {pronoun} is {age} years old." if pronoun else f"and is {age} years old."
            return f"The user is called {name} {tail}"
        if name:
            return f"The user is called {name}."
        if age is not None:
            if pronoun:
                return f"{pronoun.capitalize()} is {age} years old."
            return f"The user is {age} years old."
        return None

    def _age(self, today: date) -> int | None:
        if not self.dob:
            return None
        try:
            born = date.fromisoformat(self.dob)
        except ValueError:
            return None
        return today.year - born.year - ((today.month, today.day) < (born.month, born.day))