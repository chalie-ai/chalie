from __future__ import annotations

import logging
import threading
import uuid
from collections.abc import Callable
from dataclasses import dataclass
from typing import ClassVar, Literal, Self

from pydantic import BaseModel, ConfigDict, field_validator, model_validator

from configs.enums.channels import Channel
from configs.enums.config_type import ConfigTypeEnum
from exceptions import AskReplyInvalid
from models.thread import Thread
from models.ws_message import WsMessage
from services.time_utils import utc_now
from services.websocket import Websocket

logger = logging.getLogger(__name__)

AskKind = Literal["permission", "handoff", "question", "code"]


@dataclass(frozen=True)
class AskReply:
    """How an ask ended: ``answered`` is False when it was cancelled, and ``value``
    is then ``None``; otherwise it is the kind's answer."""

    answered: bool
    value: object | None


AskCallback = Callable[[AskReply], None]


class Origin(BaseModel):
    """The interactive turn an ask belongs to — plain data about who is asking."""

    model_config = ConfigDict(frozen=True, extra="forbid")

    type: str
    thread_id: int


class PermissionAsk(BaseModel):
    """May a run take a gated action? Answered with a bool: allowed."""

    model_config = ConfigDict(frozen=True, extra="forbid")

    action_id: str
    summary: str
    origin: Origin | None


class HandoffAsk(BaseModel):
    """A run hands its browser tab to the user until they finish. Answered with ``None``."""

    model_config = ConfigDict(frozen=True, extra="forbid")

    tab_id: str
    reason: str
    origin: Origin | None


class QuestionAnswer(BaseModel):
    """One answer a question offers: a short label and an optional line about it."""

    model_config = ConfigDict(frozen=True, extra="forbid")

    label: str
    description: str = ""


class QuestionAsk(BaseModel):
    """A run asks the user one question. Answered with a :class:`QuestionReply`."""

    model_config = ConfigDict(frozen=True, extra="forbid")

    question: str
    answers: tuple[QuestionAnswer, ...]
    multi_select: bool
    origin: Origin | None


class QuestionReply(BaseModel):
    """The answer to a question: the labels picked, or the user's own text (stripped)."""

    model_config = ConfigDict(frozen=True, extra="forbid")

    labels: tuple[str, ...] = ()
    other: str | None = None

    @field_validator("other")
    @classmethod
    def _strip_other(cls, value: str | None) -> str | None:
        return None if value is None else value.strip()

    @model_validator(mode="after")
    def _one_of(self) -> Self:
        if bool(self.labels) == (self.other is not None):
            raise ValueError("give either 'labels' or 'other'")
        return self


class CodeAsk(BaseModel):
    """A sign-in needs the user's 2FA code. Answered with a :class:`CodeReply`."""

    model_config = ConfigDict(frozen=True, extra="forbid")

    service: Literal["unifi"]
    origin: Origin | None


class CodeReply(BaseModel):
    """The answer to a code ask: the code the user typed."""

    model_config = ConfigDict(frozen=True, extra="forbid")

    code: str


@dataclass(frozen=True)
class OpenAsk:
    """One ask still waiting for a reply."""

    ask_id: str
    kind: AskKind
    data: PermissionAsk | HandoffAsk | QuestionAsk | CodeAsk
    asked_at: str

    def to_dict(self) -> dict[str, object]:
        return {
            "ask_id": self.ask_id,
            "kind": self.kind,
            "data": self.data.model_dump(mode="json"),
            "asked_at": self.asked_at,
        }


_ORIGIN_CHANNELS: dict[str, str] = {
    ConfigTypeEnum.USER.value: Channel.USER.value,
    ConfigTypeEnum.SCHEDULED.value: Channel.SCHEDULE.value,
}


def _origin_user(origin: Origin | None) -> int | None:
    if origin is None:
        return None
    channel = _ORIGIN_CHANNELS.get(origin.type)
    if channel is None:
        return None
    thread = Thread.of(channel, origin.thread_id)
    return thread.user_id if thread is not None else None


def _emit(user_id: int | None, message: WsMessage) -> None:
    if user_id is None:
        Websocket.broadcast_all(message)
    else:
        Websocket.send_to(user_id, message)


def _accepts(ask: OpenAsk, value: object) -> bool:
    if isinstance(ask.data, PermissionAsk):
        return isinstance(value, bool)
    if isinstance(ask.data, HandoffAsk):
        return value is None
    if isinstance(ask.data, CodeAsk):
        if not isinstance(value, CodeReply):
            return False
        return len(value.code) == 6 and value.code.isascii() and value.code.isdigit()
    if not isinstance(value, QuestionReply):
        return False
    if value.other is not None:
        return value.other != ""
    offered = {answer.label for answer in ask.data.answers}
    picked = set(value.labels)
    fits_mode = len(value.labels) >= 1 if ask.data.multi_select else len(value.labels) == 1
    return fits_mode and len(picked) == len(value.labels) and picked <= offered


class AskUser:
    """Open asks, keyed by ask id in the order they opened. Process-global."""

    _open: ClassVar[dict[str, tuple[OpenAsk, AskCallback, int | None]]] = {}
    _lock: ClassVar[threading.Lock] = threading.Lock()

    @classmethod
    def permission(cls, params: PermissionAsk, callback: AskCallback) -> str:
        return cls._ask("permission", params, callback)

    @classmethod
    def handoff(cls, params: HandoffAsk, callback: AskCallback) -> str:
        return cls._ask("handoff", params, callback)

    @classmethod
    def question(cls, params: QuestionAsk, callback: AskCallback) -> str:
        return cls._ask("question", params, callback)

    @classmethod
    def code(cls, params: CodeAsk, callback: AskCallback) -> str:
        return cls._ask("code", params, callback)

    @classmethod
    def reply(cls, ask_id: str, value: object) -> bool:
        with cls._lock:
            entry = cls._open.get(ask_id)
            if entry is None:
                return False
            if not _accepts(entry[0], value):
                raise AskReplyInvalid(f"A {entry[0].kind} ask cannot take that value")
            del cls._open[ask_id]
        cls._close(entry, AskReply(answered=True, value=value), "answered")
        return True

    @classmethod
    def cancel(cls, ask_id: str) -> bool:
        with cls._lock:
            entry = cls._open.pop(ask_id, None)
        if entry is None:
            return False
        cls._close(entry, AskReply(answered=False, value=None), "cancelled")
        return True

    @classmethod
    def open_asks(cls) -> list[OpenAsk]:
        with cls._lock:
            return [ask for ask, _, _ in cls._open.values()]

    @classmethod
    def open_asks_for(cls, user_id: int) -> list[OpenAsk]:
        with cls._lock:
            return [
                ask for ask, _, owner in cls._open.values()
                if owner is None or owner == user_id
            ]

    @classmethod
    def owner_of(cls, ask_id: str) -> int | None:
        with cls._lock:
            entry = cls._open.get(ask_id)
            return None if entry is None else entry[2]

    @classmethod
    def open_handoff_on(cls, tab_id: str) -> bool:
        return any(
            isinstance(ask.data, HandoffAsk) and ask.data.tab_id == tab_id
            for ask in cls.open_asks()
        )

    @classmethod
    def questions_on(cls, origin: Origin) -> list[OpenAsk]:
        return [
            ask for ask in cls.open_asks()
            if isinstance(ask.data, QuestionAsk) and ask.data.origin == origin
        ]

    @classmethod
    def _ask(cls, kind: AskKind, params: PermissionAsk | HandoffAsk | QuestionAsk | CodeAsk, callback: AskCallback) -> str:
        ask = OpenAsk(
            ask_id=uuid.uuid4().hex,
            kind=kind,
            data=params,
            asked_at=utc_now().isoformat(timespec="seconds"),
        )
        user_id = _origin_user(params.origin)
        with cls._lock:
            cls._open[ask.ask_id] = (ask, callback, user_id)
        try:
            _emit(user_id, WsMessage(type="ask_opened", **ask.to_dict()))
        except BaseException:
            with cls._lock:
                cls._open.pop(ask.ask_id, None)
            raise
        logger.info("[AskUser] opened ask_id=%s kind=%s", ask.ask_id, kind)
        return ask.ask_id

    @staticmethod
    def _close(entry: tuple[OpenAsk, AskCallback, int | None], reply: AskReply, how: str) -> None:
        ask, callback, user_id = entry
        logger.info("[AskUser] %s ask_id=%s kind=%s", how, ask.ask_id, ask.kind)
        try:
            _emit(user_id, WsMessage(type="ask_closed", ask_id=ask.ask_id))
        finally:
            try:
                callback(reply)
            except Exception:
                logger.exception("[AskUser] callback failed ask_id=%s kind=%s caller=%r", ask.ask_id, ask.kind, callback)
                raise
