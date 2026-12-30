from __future__ import annotations

from typing import Literal

from pydantic import ConfigDict, Field, field_validator

from api.dto.boundary import File
from services.thread_menu_service import thread_name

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
    held to ``MAX_SUMMARY_WORDS``, the ceiling the generated names keep to."""

    model_config = ConfigDict(
        json_schema_extra={
            "description": "Body for POST /api/threads/rename/<turn_id> — the thread's new name.\n\n"
            "Held to ``MAX_SUMMARY_WORDS``, the ceiling the generated names keep to.\n"
            "A longer name is refused, never shortened."
        }
    )

    name: str

    @field_validator("name", mode="before")
    @classmethod
    def _strip(cls, value: object) -> object:
        if not isinstance(value, str):
            return value
        return thread_name(value)


class ThreadQueueEditChange(Request):
    """Body for POST /api/threads/edit/<turn_id> — the new text of the message
    that is waiting on that thread's lane."""

    model_config = ConfigDict(
        json_schema_extra={
            "description": "Body for POST /api/threads/edit/<turn_id> — the new text of the message\n"
            "that is waiting on that thread's lane.\n\n"
            "The blank check is the handler's, not a field validator: a shape error is a\n"
            "422, and an empty message is a refusal the front end can show (400)."
        }
    )

    message: str


class ThreadProjectChange(Request):
    """Body for POST /api/threads/project/<turn_id> — the project the thread is
    filed under; ``null`` files it under none."""

    model_config = ConfigDict(
        json_schema_extra={
            "description": "Body for POST /api/threads/project/<turn_id> — the project the thread is\n"
            "filed under. ``null`` files it under none, which is how the front end's\n"
            "Uncategorised entry works; an unknown id is the handler's refusal, not a\n"
            "shape error, so the field stays unvalidated here."
        }
    )

    project_id: int | None


class ThreadSend(Request):
    """Multipart form for POST /api/threads/<id> — one message; -1 starts a
    new thread, filed under `project_id` when given."""

    text: str = ""
    type: str = "user"
    project_id: int | None = Field(default=None, ge=1, le=2**63 - 1)
    thinking_level: Literal["none", "low", "medium", "high", "max"] | None = None
    files: list[File] = Field(default_factory=list, description="Repeat the field to send several files.")
