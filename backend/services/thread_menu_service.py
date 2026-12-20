from __future__ import annotations

import logging
from collections.abc import Callable

from exceptions import ConflictError, NotFoundError, ThreadArchived
from models.project import Project
from models.thread import Thread
from models.turn_signal import TurnSignal
from services.gist_service import MAX_SUMMARY_WORDS
from services.processor_config import ProcessorConfig
from services.thread_archive_service import ThreadArchiveService
from services.thread_fork_service import ThreadForkResult, ThreadForkService
from services.websocket import Websocket

logger = logging.getLogger(__name__)

_PROJECT_MISSING = "That project doesn't exist."

_after_turn: dict[tuple[str, int], dict[str, Callable[[], None]]] = {}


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
            reason = ThreadArchiveService.archive_refusal(config.channel, turn_id)
            if reason is not None:
                raise ConflictError(reason)
        if not Thread.set_archived(config.channel, turn_id, archived):
            raise NotFoundError("Thread not found")
        _signal(config, turn_id)

    @staticmethod
    def archive_after_turn(config: ProcessorConfig, turn_id: int) -> None:
        if Thread.owned(config.channel, turn_id, config.user_id) is None:
            raise NotFoundError("Thread not found")
        reason = ThreadArchiveService.schedule_refusal(config.channel)
        if reason is None:
            reason = ThreadArchiveService.subagent_refusal(config.channel, turn_id)
        if reason is not None:
            raise ConflictError(reason)

        def run() -> None:
            ThreadMenuService.archive(config, turn_id, True)

        _after_turn.setdefault((config.channel, turn_id), {})["archive"] = run

    @staticmethod
    def fork_after_turn(config: ProcessorConfig, turn_id: int) -> None:
        if Thread.owned(config.channel, turn_id, config.user_id) is None:
            raise NotFoundError("Thread not found")
        reason = ThreadArchiveService.subagent_refusal(config.channel, turn_id, "Fork")
        if reason is not None:
            raise ConflictError(reason)

        def run() -> None:
            ThreadMenuService.fork(config, turn_id)

        _after_turn.setdefault((config.channel, turn_id), {})["fork"] = run

    @staticmethod
    def run_after_turn(channel: str, turn_id: int) -> None:
        actions = _after_turn.pop((channel, turn_id), None)
        if not actions:
            return
        for name, run in actions.items():
            try:
                run()
            except ConflictError as exc:
                logger.warning(
                    "[thread_menu] deferred %s of %s thread %s refused after its turn: %s",
                    name, channel, turn_id, exc,
                )
            except Exception:
                logger.exception(
                    "[thread_menu] deferred %s of %s thread %s failed after its turn",
                    name, channel, turn_id,
                )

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
            reason = ThreadArchiveService.refusal(source_channel, source_turn_id, "Fork")
            if reason is not None:
                raise ConflictError(reason)
            return thread

        forked = ThreadForkService.copy(config.channel, turn_id, guard)
        _signal(config, forked.turn_id)
        return forked
