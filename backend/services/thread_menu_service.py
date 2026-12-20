from __future__ import annotations

from configs.enums.channels import Channel
from exceptions import ConflictError, NotFoundError, ThreadArchived, ThreadQueued
from models.project import Project
from models.thread import Thread
from models.turn_signal import TurnSignal
from services.gist_service import MAX_SUMMARY_WORDS
from services.processor_config import ProcessorConfig
from services.thread_archive_service import ThreadArchiveService
from services.thread_fork_service import ThreadForkResult, ThreadForkService
from services.transcript_service import TranscriptService
from services.websocket import Websocket

_PROJECT_MISSING = "That project doesn't exist."
_ARCHIVE_NOTE = "This thread was archived, so its turn stopped here."


def _signal(config: ProcessorConfig, turn_id: int) -> None:
    type_value = config.type_value()
    if type_value is None:
        raise RuntimeError("A thread config always has a type")
    Websocket.send_to(config.user_id, TurnSignal.upserted(type_value, turn_id))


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
        name = thread_name(name)
        thread = Thread.owned(config.channel, turn_id, config.user_id)
        if thread is None:
            raise NotFoundError("Thread not found")
        if thread.archived:
            raise ThreadArchived(config.channel, turn_id)
        if not Thread.set_summary(config.channel, turn_id, name):
            raise NotFoundError("Thread not found")
        _signal(config, turn_id)
        return name

    @staticmethod
    def archive(config: ProcessorConfig, turn_id: int, archived: bool) -> None:
        if Thread.owned(config.channel, turn_id, config.user_id) is None:
            raise NotFoundError("Thread not found")
        if archived:
            if config.channel == Channel.SCHEDULE.value:
                raise ConflictError(ThreadArchiveService.SCHEDULE)
            from services.turn_execution_service import TurnExecutionService  # noqa: PLC0415

            stopped = TurnExecutionService.cancel_turn(config.channel, turn_id)
            TurnExecutionService.cancel_subagents(config.channel, turn_id)
            if stopped is not None:
                TranscriptService.append_settled(
                    config.channel, turn_id, config.user_id, _ARCHIVE_NOTE,
                )
        if not Thread.set_archived(config.channel, turn_id, archived):
            raise NotFoundError("Thread not found")
        _signal(config, turn_id)

    @staticmethod
    def set_project(config: ProcessorConfig, turn_id: int, project_id: int | None) -> None:
        thread = Thread.owned(config.channel, turn_id, config.user_id)
        if thread is None:
            raise NotFoundError("Thread not found")
        if thread.archived:
            raise ThreadArchived(config.channel, turn_id)
        if project_id is not None and Project.owned(project_id, config.user_id) is None:
            raise NotFoundError(_PROJECT_MISSING)
        if not Thread.set_project(config.channel, turn_id, project_id):
            raise NotFoundError("Thread not found")
        _signal(config, turn_id)

    @staticmethod
    def fork(config: ProcessorConfig, turn_id: int) -> ThreadForkResult:
        def guard(source_channel: str, source_turn_id: int) -> Thread:
            thread = Thread.owned(source_channel, source_turn_id, config.user_id)
            if thread is None:
                raise NotFoundError("Thread not found")
            return thread

        forked = ThreadForkService.copy(config.channel, turn_id, guard)
        _signal(config, forked.turn_id)
        return forked

    @staticmethod
    def create(
        config: ProcessorConfig, message: str, role: str, name: str | None,
        project_id: int | None, tool_call_id: int,
    ) -> tuple[int, str | None]:
        if name is not None:
            name = thread_name(name)
        if project_id is not None and Project.owned(project_id, config.user_id) is None:
            raise NotFoundError(_PROJECT_MISSING)
        from controllers.message_processor import MessageProcessor  # noqa: PLC0415

        mp = MessageProcessor.deliver(config, message, role=role, thread_id=0, tool_call_id=tool_call_id)
        if mp is None:
            raise ThreadQueued()
        new_turn_id = mp.turn_id
        if name is not None:
            if not Thread.set_summary(config.channel, new_turn_id, name):
                raise NotFoundError("Thread not found")
        if project_id is not None:
            if not Thread.set_project(config.channel, new_turn_id, project_id):
                raise NotFoundError("Thread not found")
        _signal(config, new_turn_id)
        return new_turn_id, name
