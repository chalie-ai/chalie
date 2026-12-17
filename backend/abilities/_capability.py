from __future__ import annotations

from abc import ABC
from collections.abc import Callable
from typing import ClassVar, cast

from abilities._ability import Ability
from abilities._result import ToolResult
from contracts.params.capability_params_bag import CapabilityParamsBag
from contracts.params.param_bag import ParamBag


class CapabilityAbility(Ability[CapabilityParamsBag], ABC):

    CAPABILITY_KEY: ClassVar[str] = ""

    ACTION_HANDLERS: ClassVar[dict[str, str]] = {}

    DEFAULT_ACTION: ClassVar[str] = ""

    NOT_CONNECTED_HINT: ClassVar[str] = "Configure it in the Brain dashboard."

    PARAMS: ClassVar[type[ParamBag] | None] = CapabilityParamsBag

    def run(self, params: CapabilityParamsBag) -> ToolResult:
        return self._dispatch(self._resolve_action(params), dict(params.extra))

    def _resolve_action(self, params: CapabilityParamsBag) -> str:
        return self.DEFAULT_ACTION if params.action is None else params.action

    def _dispatch(self, action: str, handler_params: dict[str, object], **handler_kwargs: object) -> ToolResult:
        from capabilities import load_capabilities

        mp = self.mp
        cap = load_capabilities(mp.config.user_id).get(self.CAPABILITY_KEY) if mp is not None else None
        if cap is None or not cap.is_connected():
            return ToolResult.err(
                f"{self.NAME.capitalize()} capability not connected.",
                code="not-connected",
                hint=self.NOT_CONNECTED_HINT,
                action=action,
            )

        handler_name = self.ACTION_HANDLERS.get(action)
        if handler_name is None:
            return ToolResult.err(
                f"Unknown {self.NAME} action: {action}",
                code="unknown-action",
                valid=tuple(self.ACTION_HANDLERS),
                action=action,
            )

        tool_map = {t["name"]: t["handler"] for t in cap.get_tools()}
        handler = tool_map.get(handler_name)
        if handler is None:
            return ToolResult.err(
                f"Handler '{handler_name}' not available — the required protocol "
                "may not be connected.",
                code="handler-unavailable",
                action=action,
            )

        result = cast(Callable[..., dict[str, object]], handler)(handler_params, **handler_kwargs)
        error = result.get("error") if isinstance(result, dict) else None
        if error:
            return ToolResult.err(str(error), code="capability-error", action=action)
        return ToolResult.ok(result, action=action)
