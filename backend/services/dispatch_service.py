# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import json
import logging
from typing import TYPE_CHECKING, Callable, cast

from abilities._ability import FOLLOW_UP_BLOCK, UNKNOWN_TOOL
from abilities._mcp_ability import _MCPAbility
from services.key_healer import KeyHealer
from abilities._registry import AbilityRegistry
from abilities.browser import BrowserAbility
from abilities.find_tools import FindToolsAbility
from abilities._result import ToolResult, payload_text
from exceptions import VaultLockedError
from models.tool_call import ToolCall
from services.policy_manager import PolicyManager

if TYPE_CHECKING:
    from abilities._ability import Ability
    from controllers.message_processor import MessageProcessor

logger = logging.getLogger(__name__)


class DispatchService:

    def __init__(self, mp: "MessageProcessor") -> None:
        self.mp = mp
        self._ordinals: dict[str, int] = {}
        self._previous: tuple[str, str, str] | None = None


    def dispatch(self, tool_name: str, params: dict[str, object]) -> str:
        return self._dispatch(tool_name, params, by_model=False)

    def dispatch_model_call(self, tool_name: str, params: dict[str, object]) -> str:
        return self._dispatch(tool_name, params, by_model=True)

    def _dispatch(self, tool_name: str, params: dict[str, object], *, by_model: bool) -> str:
        params, act_summary, ability = self._prepare(tool_name, params)
        call_id: int | None = None
        card: str | None = None
        if ability is None or (by_model and tool_name not in self.mp.active_tools):
            result_text = shown = UNKNOWN_TOOL.format(tool_name=tool_name)
            state, emit = ToolCall.ERROR, False
        else:
            result_text, shown, call_id, state, card = self._dispatch_bound(tool_name, ability, params, act_summary)
            emit = True
        call = (tool_name, json.dumps(params, sort_keys=True, default=str), result_text)
        repeated = by_model and call == self._previous
        self._previous = call
        if repeated:
            result_text = shown = self._render(tool_name, ToolResult.err(_ALREADY_IN_CONTEXT, code="repeated-call"))
            state = ToolCall.ERROR
        else:
            shown += self._repeat_error_steer(tool_name, result_text)
        if call_id is not None:
            self.mp.tool_call_service.finish(
                call_id=call_id, result=result_text, shown=shown, state=state, card=card,
            )
        else:
            self.mp.tool_call_service.record(
                tool_name=tool_name, params=params, result=result_text, shown=shown,
                summary=act_summary, state=state, emit=emit,
            )
        return shown

    def _prepare(
        self, tool_name: str, params: dict[str, object],
    ) -> "tuple[dict[str, object], str | None, Ability | None]":
        params = dict(params)
        act_summary = cast(
            "str | None", self.mp.provider_service.sanitize_args(params.pop("act_summary", None)),
        )
        ability = self._bind(tool_name)
        if ability is None:
            return self._scrub_values(params, ()), act_summary, None
        try:
            params = KeyHealer().heal(params, ability.get_parameters())
        except Exception:  # noqa: BLE001
            logger.exception(
                "[DispatchService] key canonicalisation failed for %s — "
                "proceeding with raw params", tool_name,
            )
        return self._scrub_values(params, ability.VERBATIM), act_summary, ability

    def _scrub_values(
        self, params: dict[str, object], verbatim: tuple[str, ...],
    ) -> dict[str, object]:
        scrub = self.mp.provider_service.sanitize_args
        return {key: value if key in verbatim else scrub(value) for key, value in params.items()}

    def _dispatch_bound(
        self,
        tool_name: str,
        ability: "Ability",
        params: dict[str, object],
        act_summary: "str | None",
    ) -> tuple[str, str, int | None, str, str | None]:
        if (pre := self._refuse_unknown(ability, params) or self._prevalidate(ability, params)) is not None:
            refused = self._render(tool_name, pre, None)
            return refused, refused, None, ToolCall.ERROR, None

        classified = ability.classify_action(params)
        action = classified if classified is not None else params.get("action")
        permission = f"{tool_name}.{action}" if action else tool_name

        ran: list[tuple[str, str, int | None, str, str | None]] = []

        def _run_gated() -> str:
            ran.append(self._execute(
                ability, params, act_summary, action if isinstance(action, str) else None,
            ))
            return ran[0][0]

        result_text = self._authorize(permission, _run_gated, act_summary)
        if not ran:
            return result_text, result_text, None, ToolCall.ERROR, None
        _, shown, call_id, state, card = ran[0]
        return result_text, shown, call_id, state, card

    def _repeat_error_steer(self, tool_name: str, result_text: str) -> str:
        if not self.failed(tool_name, result_text):
            return ""
        seen = any(
            call.tool_name == tool_name and call.result == result_text
            for call in self.mp.tool_call_service.by_exchange()
        )
        return _REPEAT_ERROR_STEER if seen else ""


    def _authorize(self, permission: str, callback: "Callable[[], str]", summary: str | None = None) -> str:
        return PolicyManager().authorize(
            user_id=self.mp.config.user_id,
            channel=self.mp.config.policy_channel,
            permission=permission,
            callback=callback,
            can_ask=self.mp.config.CAN_ASK,
            should_stop=self.mp.turn_execution_service.should_stop,
            origin=self.mp.origin,
            summary=summary or "",
        )


    def _bind(self, tool_name: str) -> "Ability | None":
        if tool_name.startswith("_mcp_"):
            return _MCPAbility(tool_name, mp=self.mp)
        try:
            template = AbilityRegistry.get(tool_name)
        except KeyError:
            return None
        return type(template)(mp=self.mp)


    def _execute(
        self, ability: "Ability", params: dict[str, object], act_summary: "str | None" = None,
        action: "str | None" = None,
    ) -> tuple[str, str, "int | None", str, "str | None"]:
        tool_name = ability.NAME

        call_id = self.mp.tool_call_service.start(
            tool_name=tool_name, params=params, summary=act_summary,
        )

        tr = self._run(ability, params, call_id)

        ordinal = None
        card = None
        if tr.rich is not None and self.mp.config.RENDERS_CARDS:
            if ability.CARD_INSTRUCTION:
                ordinal = self._next_ordinal(tool_name)
            if not ability.CARD_INSTRUCTION or ability.CARD_TAG_OPTIONAL:
                card = json.dumps(tr.rich, ensure_ascii=False, separators=(",", ":"))

        state = ToolCall.ERROR if tr.status == "error" else ToolCall.DONE

        bare = self._render(tool_name, tr, ordinal, card_instruction=ability.CARD_INSTRUCTION)
        follow_up = ability.follow_up(tr, action)
        shown = (
            self._render(
                tool_name, tr, ordinal, follow_up=follow_up, card_instruction=ability.CARD_INSTRUCTION,
            )
            if follow_up
            else bare
        )
        return bare, shown, call_id, state, card


    def _refuse_unknown(self, ability: "Ability", params: dict[str, object]) -> "ToolResult | None":
        properties = ability.get_parameters().get("properties")
        if not isinstance(properties, dict):
            if isinstance(ability, _MCPAbility):
                return None
            properties = {}
        unknown = [key for key in params if key not in properties]
        if not unknown:
            return None
        return ToolResult.err(
            f"Unknown parameter(s): {', '.join(unknown)}. Nothing was done.",
            code="unknown-params",
            valid=tuple(str(key) for key in properties),
        )


    def _prevalidate(self, ability: "Ability", params: dict[str, object]) -> "ToolResult | None":
        action_map = ability.ACTION_REQUIRED
        if not action_map:
            return None

        action = params.get("action")
        key = action if isinstance(action, str) else ""
        if key not in action_map:
            return ToolResult.err(
                f"Unknown action {action!r}." if action is not None
                else "This tool requires an 'action'.",
                code="unknown-action",
                valid=tuple(k for k in action_map if k),
            )

        missing = [p for p in action_map[key] if not params.get(p)]
        if missing:
            named = ", ".join(missing)
            return ToolResult.err(
                f"Missing required parameter(s) for action {key!r}: {named}."
                if key else f"Missing required parameter(s): {named}.",
                code="missing-params",
                valid=tuple(action_map[key]),
            )
        return None


    def _run(self, ability: "Ability", params: dict[str, object], call_id: "int | None") -> ToolResult:
        ability.tool_call_id = call_id

        try:
            if ability.PARAMS is None:
                raw = ability.run(params)
            else:
                built = ability.PARAMS.from_params(params)
                if isinstance(built, ToolResult):
                    return built
                raw = ability.run(built)
        except Exception as exc:  # noqa: BLE001
            try:
                if isinstance(exc, VaultLockedError):
                    return ToolResult.err(
                        "This function is currently unavailable. "
                        "The vault is locked. "
                        "Notify the user that you could not complete this action "
                        "because they were logged out",
                        code="vault-locked",
                    )
            except ImportError:
                pass
            logger.exception("[DispatchService] %s failed", ability.NAME)
            return ToolResult.err(f"Error: {exc}", code="unhandled-exception")

        if not isinstance(raw, ToolResult):
            offending = type(raw).__name__
            logger.error(
                "[DispatchService] %s.run() returned a non-ToolResult (%s) — every "
                "ability must return abilities._result.ToolResult via ok()/err().",
                ability.NAME, offending,
            )
            return ToolResult.err(
                f"{ability.NAME} returned a non-canonical result of type "
                f"{offending}; abilities must return a ToolResult.",
                code="non-canonical-result",
            )
        return raw

    def _next_ordinal(self, tool_name: str) -> int:
        self._ordinals[tool_name] = self._ordinals.get(tool_name, 0) + 1
        return self._ordinals[tool_name]

    def _render(
        self,
        tool_name: str,
        tr: ToolResult,
        ordinal: "int | None" = None,
        follow_up: str = "",
        card_instruction: str = "",
    ) -> str:
        if tr.status == "error":
            head_parts = ["status=error", f"code={tr.code}"]
            head_parts.extend(f"{k}={self._meta_val(v)}" for k, v in tr.meta.items())
            lines = [f"[{tool_name}({', '.join(head_parts)})]", str(tr.body)]
            if tr.hint:
                lines.append(f"hint: {tr.hint}")
            if tr.valid:
                lines.append(f"valid: {' | '.join(tr.valid)}")
            lines.append(f"[end:{tool_name}]")
            return "\n".join(lines)

        head_parts = ["status=success"]
        head_parts.extend(f"{k}={self._meta_val(v)}" for k, v in tr.meta.items())
        body_str = payload_text(tr.body)

        if ordinal is not None and tr.rich is not None:
            body_str = self._render_rich(tool_name, tr, ordinal, card_instruction)

        if follow_up:
            body_str = f"{body_str}\n{FOLLOW_UP_BLOCK.format(text=follow_up)}"

        return f"[{tool_name}({', '.join(head_parts)})]\n{body_str}\n[end:{tool_name}]"

    @staticmethod
    def failed(tool_name: str, rendered: str) -> bool:
        return rendered.startswith(f"[{tool_name}(status=error")

    @staticmethod
    def read_browser_page(result: str) -> tuple[str, str]:
        prefix = f"[{BrowserAbility.NAME}("
        header, _, rest = result.partition("\n")
        if not (header.startswith(prefix) and header.endswith(")]")):
            raise ValueError("not a browser envelope")
        meta = header[len(prefix):-2]
        if not meta.startswith(("status=success", "status=error")):
            raise ValueError("header carries no status")
        fields, _, title_meta = meta.partition(", title=")
        url: object = {key: value for key, _, value in (f.partition("=") for f in fields.split(", "))}.get("url")
        title: object = title_meta
        if url is None and meta.startswith("status=success"):
            body = json.loads(rest.partition("\n")[0])
            page = body.get("page") if isinstance(body, dict) else None
            if not isinstance(page, dict):
                raise ValueError("success body carries no page object")
            url, title = page.get("url"), page.get("title")
        if not url:
            return "", ""
        if not isinstance(url, str):
            raise ValueError("page url is not a string")
        return url, title if isinstance(title, str) else ""

    def _render_rich(self, tool_name: str, tr: ToolResult, ordinal: int, card_instruction: str) -> str:
        tag = f"{tool_name}_{ordinal}"
        payload_json = json.dumps(tr.rich, ensure_ascii=False, separators=(",", ":"))
        instruction = card_instruction.format(tag=tag)
        return f"{payload_json}\n\n{instruction}"

    def _meta_val(self, v: object) -> str:
        if isinstance(v, bool):
            return "true" if v else "false"
        return str(v)


_REPEAT_ERROR_STEER = (
    f"\n\n[loop-guard] You already made this exact call this turn and got the same "
    f"error. Do NOT call it again the same way. First, look up the tool's correct "
    f"inputs with the `{FindToolsAbility.NAME}` tool and fix your input, then try once more. If "
    f"it still fails, stop retrying: tell the user what error you are getting, that "
    f"this tool may not be working right now, and ask them how they want to proceed."
)

_ALREADY_IN_CONTEXT = (
    "The result of this tool is already in context. Do not use re-call it without "
    "changing the supplied arguments"
)
