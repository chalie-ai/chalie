from __future__ import annotations

from dataclasses import dataclass
from datetime import datetime
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from services.cron_schedule import validate_cron
from services.time_utils import utc_now

_ACTIONS = ("create", "list", "search", "cancel", "update", "enable", "disable")


def _message(params: dict[str, object]) -> str | ToolResult:
    raw = params.get(Keys.message)
    message = raw.strip() if isinstance(raw, str) else ""
    if not message:
        return ToolResult.err(
            "message is required for create.",
            code="missing-message",
            hint="pass the prompt text in 'message'.",
        )
    if len(message) > 1000:
        return ToolResult.err(
            "message exceeds 1000 characters.",
            code="message-too-long",
            hint="shorten the prompt text to 1000 characters or fewer.",
        )
    return message


def _start_at(params: dict[str, object]) -> datetime | ToolResult:
    raw = ParamBag.str_default(params, Keys.start_at, default="")
    if isinstance(raw, ToolResult):
        return raw
    text = raw.strip()
    if not text:
        return utc_now()
    try:
        return datetime.fromisoformat(text)
    except (ValueError, TypeError) as parse_err:
        return ToolResult.err(
            f"Could not understand start_at {text!r}: {parse_err}",
            code="invalid-time",
            hint=(
                "pass start_at as a local wall-clock ISO timestamp, e.g. "
                "'2026-03-20T09:00:00' — take the date and time from the stamp "
                "on the current message (e.g. '[Fri 2026-09-04 10:12]' → "
                "'2026-09-04T10:12:00': user-local wall clock, seconds ':00', "
                "no timezone suffix)."
            ),
        )


def _cron_field(params: dict[str, object], key: str) -> str:
    raw = params.get(key)
    if raw is None:
        return "*"
    if isinstance(raw, float) and raw.is_integer():
        raw = int(raw)
    text = str(raw).strip()
    return text or "*"


def _create_fields(
    params: dict[str, object],
) -> tuple[str, datetime, str, str, str, str, str] | ToolResult:
    message = _message(params)
    if isinstance(message, ToolResult):
        return message
    start_at = _start_at(params)
    if isinstance(start_at, ToolResult):
        return start_at
    minute = _cron_field(params, Keys.minute)
    hour = _cron_field(params, Keys.hour)
    day = _cron_field(params, Keys.day)
    month = _cron_field(params, Keys.month)
    weekday = _cron_field(params, Keys.weekday)

    try:
        validate_cron(minute, hour, day, month, weekday)
    except ValueError as cron_err:
        return ToolResult.err(
            str(cron_err),
            code="invalid-cron",
            hint=(
                "each field is a numeric crontab expression: '*' (every), a "
                "number, a 'N-M' range, a '*/S' step, or a comma list — e.g. "
                "minute='*/5' fires every 5 minutes; hour='9', minute='0' fires "
                "at 09:00; weekday='1-5' restricts to weekdays."
            ),
        )

    return message, start_at, minute, hour, day, month, weekday


def _target(params: dict[str, object], *, verb: str) -> tuple[str, str] | ToolResult:
    raw_id = ParamBag.str_default(params, Keys.item_id, default="")
    if isinstance(raw_id, ToolResult):
        return raw_id
    raw_message = ParamBag.str_default(params, Keys.message, default="")
    if isinstance(raw_message, ToolResult):
        return raw_message
    item_id = raw_id.strip()
    message = raw_message.strip()
    if not item_id and not message:
        return ToolResult.err(
            f"item_id or message is required to {verb}.",
            code=f"{verb}-target-required",
            hint="pass item_id (exact) or message (fuzzy match).",
        )
    return item_id, message


class ScheduleParamsBag(ParamBag):
    """Router and boundary type: ``ScheduleAbility.run()`` is annotated with
    this class, but every instance that reaches it is one of the leaves below."""

    __slots__ = ()

    @classmethod
    def from_params(cls, params: dict[str, object]) -> ScheduleParamsBag | ToolResult:
        match params.get(Keys.action):
            case "create":
                return ScheduleCreateParams.from_params(params)
            case "list":
                return ScheduleListParams.from_params(params)
            case "search":
                return ScheduleSearchParams.from_params(params)
            case "cancel":
                return ScheduleCancelParams.from_params(params)
            case "update":
                return ScheduleUpdateParams.from_params(params)
            case "enable":
                return ScheduleEnableParams.from_params(params)
            case "disable":
                return ScheduleDisableParams.from_params(params)
            case unknown:
                return ToolResult.err(
                    f"Unknown scheduler action: {unknown!r}.",
                    code="unknown-action",
                    hint="choose one of the valid actions below.",
                    valid=_ACTIONS,
                )


@dataclass(frozen=True, slots=True)
class ScheduleCreateParams(ScheduleParamsBag):
    message: str
    start_at: datetime
    minute: str
    hour: str
    day: str
    month: str
    weekday: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        fields = _create_fields(params)
        if isinstance(fields, ToolResult):
            return fields
        message, start_at, minute, hour, day, month, weekday = fields
        return cls(
            message=message, start_at=start_at, minute=minute,
            hour=hour, day=day, month=month, weekday=weekday,
        )


@dataclass(frozen=True, slots=True)
class ScheduleUpdateParams(ScheduleCreateParams):
    item_id: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        fields = _create_fields(params)
        if isinstance(fields, ToolResult):
            return fields
        message, start_at, minute, hour, day, month, weekday = fields
        item_id = cls.require_str(params, Keys.item_id)
        if isinstance(item_id, ToolResult):
            return item_id
        return cls(
            item_id=item_id,
            message=message,
            start_at=start_at,
            minute=minute,
            hour=hour,
            day=day,
            month=month,
            weekday=weekday,
        )


@dataclass(frozen=True, slots=True)
class ScheduleListParams(ScheduleParamsBag):
    """List reads no parameters — the leaf exists so ``run()`` can narrow."""

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        return cls()


@dataclass(frozen=True, slots=True)
class ScheduleSearchParams(ScheduleParamsBag):
    query: str
    limit: int

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        query = cls.require_str(params, Keys.query)
        if isinstance(query, ToolResult):
            return query
        limit = cls.clamp_int(params, Keys.limit, default=5, lo=1, hi=50)
        if isinstance(limit, ToolResult):
            return limit
        return cls(query=query, limit=limit)


@dataclass(frozen=True, slots=True)
class ScheduleCancelParams(ScheduleParamsBag):
    """Target of the hard delete: ``item_id`` (exact) or ``message`` (fuzzy) —
    the bag guarantees at least one is non-blank."""

    item_id: str
    message: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        target = _target(params, verb="cancel")
        if isinstance(target, ToolResult):
            return target
        item_id, message = target
        return cls(item_id=item_id, message=message)


@dataclass(frozen=True, slots=True)
class ScheduleEnableParams(ScheduleParamsBag):
    """Target of the enable toggle — same id-or-message contract as cancel."""

    item_id: str
    message: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        target = _target(params, verb="enable")
        if isinstance(target, ToolResult):
            return target
        item_id, message = target
        return cls(item_id=item_id, message=message)


@dataclass(frozen=True, slots=True)
class ScheduleDisableParams(ScheduleParamsBag):
    """Target of the disable toggle — same id-or-message contract as cancel."""

    item_id: str
    message: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        target = _target(params, verb="disable")
        if isinstance(target, ToolResult):
            return target
        item_id, message = target
        return cls(item_id=item_id, message=message)
