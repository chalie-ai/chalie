"""Inbound DTO for the thread-settings action."""

from __future__ import annotations

from typing import Literal

from pydantic import field_validator

from services.gist_service import MAX_SUMMARY_WORDS

from .request import Request


class ThreadSettingsChange(Request):
    """Body for POST /api/threads/settings/<turn_id> — the model and thinking
    level the thread runs on from its next message."""

    provider_id: int
    thinking_level: Literal["auto", "medium", "high"]


class ThreadArchiveChange(Request):
    """Body for POST /api/threads/archive/<turn_id> — archive the thread, or
    bring it back to the thread list."""

    archived: bool


class ThreadRenameChange(Request):
    """Body for POST /api/threads/rename/<turn_id> — the thread's new name.

    Held to ``MAX_SUMMARY_WORDS``, the ceiling the generated names keep to.
    A longer name is refused, never shortened."""

    name: str

    @field_validator("name", mode="before")
    @classmethod
    def _strip(cls, value: object) -> object:
        """Trim the name, rejecting one that is empty or over the ceiling."""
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
    that is waiting on that thread's lane.

    The blank check is the handler's, not a field validator: a shape error is a
    422, and an empty message is a refusal the front end can show (400)."""

    message: str


class ThreadProjectChange(Request):
    """Body for POST /api/threads/project/<turn_id> — the project the thread is
    filed under. ``null`` files it under none, which is how the front end's
    Uncategorised entry works; an unknown id is the handler's refusal, not a
    shape error, so the field stays unvalidated here."""

    project_id: int | None
