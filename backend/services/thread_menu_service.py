from __future__ import annotations

from exceptions import ConflictError, NotFoundError, ThreadArchived
from models.project import Project
from models.thread import Thread
from models.turn_signal import TurnSignal
from services.gist_service import MAX_SUMMARY_WORDS
from services.processor_config import ProcessorConfig
from services.thread_archive_service import ThreadArchiveService
from services.thread_fork_service import ThreadForkResult, ThreadForkService
from services.websocket import Websocket

_PROJECT_MISSING = "That project doesn't exist."


def thread_name(value: str) -> str:
    stripped = value.strip()
    if not stripped:
        raise ValueError("A thread name can't be empty")
    if len(stripped.split()) > MAX_SUMMARY_WORDS:
        raise ValueError(f"A thread name is at most {MAX_SUMMARY_WORDS} words")
    return stripped


class ThreadMenuService:
    """The thread-menu rules shared by the HTTP actions and the agent tools."""

    @staticmethod
    def rename(config: ProcessorConfig, turn_id: int, name: str) -> str:
        type_value = config.type_value()
        if type_value is None:
            raise RuntimeError("A thread config always has a type")
        name = thread_name(name)
        thread = Thread.owned(config.channel, turn_id, config.user_id)
        if thread is not None and thread.archived:
            raise ThreadArchived(config.channel, turn_id)
        if not Thread.set_summary(config.channel, turn_id, name):
            raise NotFoundError("Thread not found")
        Websocket.send_to(config.user_id, TurnSignal.upserted(type_value, turn_id))
        return name

    @staticmethod
    def archive(config: ProcessorConfig, turn_id: int, archived: bool) -> None:
        type_value = config.type_value()
        if type_value is None:
            raise RuntimeError("A thread config always has a type")
        if Thread.owned(config.channel, turn_id, config.user_id) is None:
            raise NotFoundError("Thread not found")
        if archived:
            reason = ThreadArchiveService.archive_refusal(config.channel, turn_id)
            if reason is not None:
                raise ConflictError(reason)
        if not Thread.set_archived(config.channel, turn_id, archived):
            raise NotFoundError("Thread not found")
        Websocket.send_to(config.user_id, TurnSignal.upserted(type_value, turn_id))

    @staticmethod
    def set_project(config: ProcessorConfig, turn_id: int, project_id: int | None) -> None:
        type_value = config.type_value()
        if type_value is None:
            raise RuntimeError("A thread config always has a type")
        thread = Thread.owned(config.channel, turn_id, config.user_id)
        if thread is None:
            raise NotFoundError("Thread not found")
        if thread.archived:
            raise ThreadArchived(config.channel, turn_id)
        if project_id is not None and Project.owned(project_id, config.user_id) is None:
            raise NotFoundError(_PROJECT_MISSING)
        if not Thread.set_project(config.channel, turn_id, project_id):
            raise NotFoundError("Thread not found")
        Websocket.send_to(config.user_id, TurnSignal.upserted(type_value, turn_id))

    @staticmethod
    def fork(config: ProcessorConfig, turn_id: int) -> ThreadForkResult:
        type_value = config.type_value()
        if type_value is None:
            raise RuntimeError("A thread config always has a type")

        def guard(source_channel: str, source_turn_id: int) -> Thread:
            thread = Thread.owned(source_channel, source_turn_id, config.user_id)
            if thread is None:
                raise NotFoundError("Thread not found")
            reason = ThreadArchiveService.refusal(source_channel, source_turn_id, "Fork")
            if reason is not None:
                raise ConflictError(reason)
            return thread

        forked = ThreadForkService.copy(config.channel, turn_id, guard)
        Websocket.send_to(config.user_id, TurnSignal.upserted(type_value, forked.turn_id))
        return forked
