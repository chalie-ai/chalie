from __future__ import annotations

from typing import Literal

from pydantic import field_validator

from services.gist_service import MAX_SUMMARY_WORDS

from .request import Request


class ThreadSettingsChange(Request):
    """Body for POST /api/threads/settings/<turn_id> — the model and thinking
    level the thread runs on from its next message."""

    provider_id: int
    thinking_level: Literal["none", "low", "medium", "high", "max"]


class ThreadArchiveChange(Request):
    """Body for POST /api/threads/archive/<turn_id> — archive the thread, or
    bring it back to the thread list."""

    archived: bool


class ThreadRenameChange(Request):
    """Body for POST /api/threads/rename/<turn_id> — the thread's new name,
    held to ``MAX_SUMMARY_WORDS``; a longer name is refused, never shortened."""

    name: str

    @field_validator("name", mode="before")
    @classmethod
    def _strip(cls, value: object) -> object:
        if not isinstance(value, str):
            return value
        stripped = value.strip()
        if not stripped:
            raise ValueError("A thread name can't be empty")
        if len(stripped.split()) > MAX_SUMMARY_WORDS:
            raise ValueError(f"A thread name is at most {MAX_SUMMARY_WORDS} words")
        return stripped


class ThreadQueueEditChange(Request):
    """Body for POST /api/threads/edit/<turn_id> — the new text of the message
    waiting on the thread's lane; a blank message is the handler's refusal (400)."""

    message: str


class ThreadProjectChange(Request):
    """Body for POST /api/threads/project/<turn_id> — the project the thread is
    filed under; ``null`` means none, unknown ids are the handler's refusal."""

    project_id: int | None
