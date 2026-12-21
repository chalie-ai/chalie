# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from typing import TYPE_CHECKING, cast

from abilities._result import ToolResult
from abilities.create_project import CreateProjectAbility
from abilities.list_threads import ListThreadsAbility
from abilities.message_thread import NOT_FOUND, thread_label
from configs.enums.channels import Channel
from exceptions import ConflictError, NotFoundError, ThreadArchived
from models.project import Project
from models.thread import Thread

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

_NEED_THREAD_ID = (
    "This turn runs on the {channel} channel, not a chat thread. "
    "Pass a thread_id from {list_threads}."
)


def target_thread(mp: MessageProcessor, thread_id: int | None) -> int | ToolResult:
    if thread_id is None:
        if mp.channel != Channel.USER:
            return ToolResult.err(
                _NEED_THREAD_ID.format(
                    channel=mp.channel, list_threads=ListThreadsAbility.NAME
                ),
                code="thread-id-required",
            )
        return mp.turn_id
    return thread_id


def refused(exc: Exception, turn_id: int) -> ToolResult:
    if isinstance(exc, NotFoundError):
        return ToolResult.err(
            NOT_FOUND.format(thread_id=turn_id, list_threads=ListThreadsAbility.NAME),
            code="thread-not-found",
        )
    if isinstance(exc, ThreadArchived):
        return ToolResult.err(str(exc), code="thread-archived")
    if isinstance(exc, ConflictError):
        return ToolResult.err(str(exc), code="thread-conflict")
    if isinstance(exc, ValueError):
        return ToolResult.err(str(exc), code="invalid-name")
    raise exc


def label(turn_id: int) -> str:
    row = Thread.of(Channel.USER, turn_id)
    return thread_label(row) if row is not None else f"#{turn_id}"


def project_target(user_id: int, project: str | None) -> tuple[int | None, str] | ToolResult:
    wanted = (project or "").strip()
    if not wanted:
        return (None, "")
    projects = Project.for_user(user_id)
    match = next((p for p in projects if p.name.strip() == wanted), None)
    if match is None:
        match = next(
            (p for p in projects if p.name.strip().lower() == wanted.lower()), None
        )
    if match is None:
        listed = ", ".join(p.name for p in projects) or "none yet"
        return ToolResult.err(
            f"No project named {wanted}. Your projects: {listed}. "
            f"Create one with {CreateProjectAbility.NAME}.",
            code="project-not-found",
        )
    return (cast("int", match.id), match.name)