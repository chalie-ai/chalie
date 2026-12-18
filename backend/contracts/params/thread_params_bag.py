from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class ListThreadsParams(ParamBag):
    """Empty bag — ``list_threads`` accepts no parameters."""

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        return cls()


@dataclass(frozen=True, slots=True)
class MessageThreadParams(ParamBag):
    """``thread_id`` — the thread to message; ``message`` — what to send it."""

    thread_id: int
    message: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        if isinstance(thread_id := cls.require_int(params, Keys.thread_id, lo=1), ToolResult):
            return thread_id
        if isinstance(message := cls.require_str(params, Keys.message), ToolResult):
            return message
        return cls(thread_id=thread_id, message=message)


@dataclass(frozen=True, slots=True)
class RenameThreadParams(ParamBag):
    """``thread_id`` — the thread to rename, omitted for this turn's; ``name`` — its new name."""

    thread_id: int | None
    name: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        if isinstance(thread_id := cls.opt_int(params, Keys.thread_id, lo=1), ToolResult):
            return thread_id
        if isinstance(name := cls.require_str(params, Keys.name_), ToolResult):
            return name
        return cls(thread_id=thread_id, name=name)


@dataclass(frozen=True, slots=True)
class ArchiveThreadParams(ParamBag):
    """``thread_id`` — the thread to archive, omitted for this turn's."""

    thread_id: int | None

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        if isinstance(thread_id := cls.opt_int(params, Keys.thread_id, lo=1), ToolResult):
            return thread_id
        return cls(thread_id=thread_id)


@dataclass(frozen=True, slots=True)
class SetThreadProjectParams(ParamBag):
    """``thread_id`` — the thread to file, omitted for this turn's; ``project`` — the project's name; empty or absent files it under none."""

    thread_id: int | None
    project: str | None

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        if isinstance(thread_id := cls.opt_int(params, Keys.thread_id, lo=1), ToolResult):
            return thread_id
        if isinstance(project := cls.opt_str(params, Keys.project), ToolResult):
            return project
        return cls(thread_id=thread_id, project=project)


@dataclass(frozen=True, slots=True)
class CreateProjectParams(ParamBag):
    """``name`` — the project's name; ``colour`` — a preset colour, absent for the next in rotation."""

    name: str
    colour: str | None

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        if isinstance(name := cls.require_str(params, Keys.name_), ToolResult):
            return name
        if isinstance(colour := cls.opt_str(params, Keys.colour), ToolResult):
            return colour
        return cls(name=name, colour=colour)


@dataclass(frozen=True, slots=True)
class ForkThreadParams(ParamBag):
    """``thread_id`` — the thread to fork, omitted for this turn's."""

    thread_id: int | None

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        if isinstance(thread_id := cls.opt_int(params, Keys.thread_id, lo=1), ToolResult):
            return thread_id
        return cls(thread_id=thread_id)
