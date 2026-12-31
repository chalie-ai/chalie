from __future__ import annotations

from abc import ABC, abstractmethod

from abilities._result import ToolResult
from configs.enums.plan_task_status import PlanTaskStatus


class ParamBag(ABC):
    """Base class of the per-ability typed input bags and their shared validators."""

    __slots__ = ()

    @classmethod
    @abstractmethod
    def from_params(cls, params: dict[str, object]) -> ParamBag | ToolResult:
        """Invoked by DispatchService._run, through ability.PARAMS."""

    @staticmethod
    def _missing(params: dict[str, object], key: str) -> ToolResult:
        received = "|".join(params.keys()) or "none"
        return ToolResult.err(
            f"Required parameter '{key}' is missing.",
            code="missing-params",
            hint=f"pass '{key}' (received: {received})",
            valid=(key,),
        )

    @staticmethod
    def require_str(params: dict[str, object], key: str) -> str | ToolResult:
        value = params.get(key)
        if not isinstance(value, str) or not value.strip():
            return ParamBag._missing(params, key)
        return value.strip()

    @staticmethod
    def require_int(params: dict[str, object], key: str, *, lo: int) -> int | ToolResult:
        value = ParamBag.opt_int(params, key, lo=lo)
        return ParamBag._missing(params, key) if value is None else value

    @staticmethod
    def require_status(params: dict[str, object], key: str) -> PlanTaskStatus | ToolResult:
        raw = params.get(key)
        status = PlanTaskStatus.parse(raw)
        if status is None:
            return ToolResult.err(
                f"Unknown status: {raw!r}.", code="invalid-status", valid=PlanTaskStatus.values(),
            )
        return status

    @staticmethod
    def require_str_list(params: dict[str, object], key: str) -> list[str] | ToolResult:
        value = params.get(key)
        if not isinstance(value, list) or not value:
            received = "|".join(params.keys()) or "none"
            return ToolResult.err(
                f"Required parameter '{key}' must be a non-empty list.",
                code="missing-params",
                hint=f"pass '{key}' as a list of strings (received: {received})",
                valid=(key,),
            )
        items: list[str] = []
        for i, item in enumerate(value):
            if not isinstance(item, str):
                return ToolResult.err(
                    f"'{key}' item at index {i} must be a string.",
                    code="invalid-param",
                    hint=f"pass '{key}' as a list of strings.",
                )
            items.append(item)
        return items

    @staticmethod
    def opt_str(params: dict[str, object], key: str) -> str | None | ToolResult:
        value = params.get(key)
        if value is None:
            return None
        if not isinstance(value, str):
            return ToolResult.err(
                f"'{key}' must be text.",
                code="invalid-param",
                hint=f"pass '{key}' as a string.",
            )
        return value

    @staticmethod
    def opt_int(params: dict[str, object], key: str, *, lo: int) -> int | None | ToolResult:
        value = params.get(key)
        if value is None:
            return None
        if not isinstance(value, int) or isinstance(value, bool):
            return ToolResult.err(
                f"'{key}' must be an integer.",
                code="invalid-param",
                hint=f"pass '{key}' as an integer ≥ {lo}.",
            )
        if value < lo:
            return ToolResult.err(
                f"'{key}' must be an integer ≥ {lo}.",
                code="invalid-param",
                hint=f"got {value}; pass at least {lo}.",
            )
        return value

    @staticmethod
    def str_default(params: dict[str, object], key: str, *, default: str) -> str | ToolResult:
        value = params.get(key)
        if value is None:
            return default
        if not isinstance(value, str):
            return ToolResult.err(
                f"'{key}' must be text.",
                code="invalid-param",
                hint=f"pass '{key}' as a string.",
            )
        return value

    @staticmethod
    def flag(params: dict[str, object], key: str) -> bool:
        return bool(params.get(key))

    @staticmethod
    def bool_default(params: dict[str, object], key: str, *, default: bool) -> bool | ToolResult:
        value = params.get(key)
        if value is None:
            return default
        if isinstance(value, bool):
            return value
        if isinstance(value, str):
            stripped = value.strip().lower()
            if stripped == "true":
                return True
            if stripped == "false":
                return False
        return ToolResult.err(
            f"'{key}' must be a boolean.",
            code="invalid-param",
            hint=f"pass '{key}' as true or false.",
        )

    @staticmethod
    def clamp_int(params: dict[str, object], key: str, *, default: int, lo: int, hi: int) -> int | ToolResult:
        value = params.get(key)
        if value is None:
            return default
        if isinstance(value, int) and not isinstance(value, bool):
            numeric = value
        elif isinstance(value, float):
            numeric = int(value)
        else:
            try:
                numeric = int(str(value))
            except ValueError:
                return ToolResult.err(
                    f"'{key}' must be a number.",
                    code="invalid-param",
                    hint=f"pass a number between {lo} and {hi}.",
                )
        return max(lo, min(hi, numeric))
