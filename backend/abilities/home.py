from __future__ import annotations

from typing import TYPE_CHECKING, ClassVar, cast

from abilities._capability import CapabilityAbility
from configs.enums.param_key import Keys
from abilities._result import ToolResult
from contracts.params.capability_params_bag import CapabilityParamsBag
from configs.enums.ability_category import AbilityCategory

if TYPE_CHECKING:
    from collections.abc import Callable
    from typing import Protocol

    class _Capability(Protocol):
        def is_connected(self) -> bool: ...
        def get_tools(self) -> list[dict[str, object]]: ...

_ENTITY_ACTIONS = ("get_state", "control", "subscribe_events")

_MAX_CANDIDATES = 5

_LIST_ROW_KEYS = {"list_devices": "devices", "list_automations": "automations"}


class HomeAbility(CapabilityAbility):
    CAPABILITY_KEY: ClassVar[str] = "home"
    NAME: ClassVar[str] = "home"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.SMART_HOME
    DEFAULT_ACTION: ClassVar[str] = "list_devices"
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ("smart home", "home assistant", "lights")
    NOT_CONNECTED_HINT: ClassVar[str] = (
        "Configure the Home Assistant integration in the Brain dashboard."
    )

    ACTION_HANDLERS: ClassVar[dict[str, str]] = {
        "list_devices": "list_devices",
        "get_state": "get_state",
        "control": "control",
        "list_automations": "list_automations",
        "trigger_automation": "trigger_automation",
        "subscribe_events": "subscribe_events",
    }

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {
        "list_devices": (),
        "get_state": (Keys.entity_id,),
        "control": (Keys.entity_id, Keys.service),
        "list_automations": (),
        "trigger_automation": (Keys.automation_id,),
        "subscribe_events": (Keys.entity_id,),
    }

    def get_summary(self) -> str:
        return (
            "Control smart home devices and automations via the connected "
            "Home Assistant instance. Available when the user asks about "
            "devices, lights, climate, sensors, or automations."
        )

    def get_examples(self) -> list[str]:
        return [
            "turn on the living room light",
            "what's the temperature in the bedroom",
            "is the front door locked",
            "turn off all lights downstairs",
            "what automations do I have",
            "trigger the good morning routine",
            "what devices are currently on",
            "set the thermostat to 21 degrees",
        ]

    def get_search_tooltip(self) -> str:
        return "smart home control"

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.action: {
                "type": "string",
                "enum": [
                    "list_devices",
                    "get_state",
                    "control",
                    "list_automations",
                    "trigger_automation",
                    "subscribe_events",
                ],
                "description": (
                    "list_devices -- list entities, optionally filtered by domain or area. "
                    "get_state -- get current state of one entity by entity_id. "
                    "control -- call a service on an entity (turn_on, turn_off, set_temperature, etc.). "
                    "list_automations -- list all automations with their enabled state. "
                    "trigger_automation -- manually trigger an automation by automation_id. "
                    "subscribe_events -- subscribe to real-time state changes for an entity."
                ),
            },
            Keys.entity_id: {
                "type": "string",
                "description": (
                    "HA entity ID, e.g. 'light.living_room'. Must name a real "
                    "entity — call list_devices first if unsure."
                ),
            },
            Keys.domain: {
                "type": "string",
                "description": "list_devices: filter by HA domain (light, switch, sensor, climate, lock, etc.).",
            },
            Keys.area: {
                "type": "string",
                "description": "list_devices: filter by area name.",
            },
            Keys.service: {
                "type": "string",
                "description": "control: service to call, e.g. 'turn_on', 'turn_off', 'toggle'.",
            },
            Keys.service_data: {
                "type": "object",
                "description": "control: extra service data (brightness, temperature, etc.).",
            },
            Keys.automation_id: {
                "type": "string",
                "description": (
                    "trigger_automation: automation entity_id (e.g. "
                    "'automation.good_morning'). Must name a real automation — call "
                    "list_automations first if unsure."
                ),
            },
            Keys.limit: {"type": "integer", "description": "Max devices to list (default 50)"},
        },
        "required": [Keys.action],
    }

    def run(self, params: CapabilityParamsBag) -> ToolResult:
        action = self._resolve_action(params)

        cap = self._connected_capability()
        if cap is not None:
            if action in _ENTITY_ACTIONS:
                guard = self._guard_entity(cap, action, str(params.extra.get(Keys.entity_id, "")))
                if guard is not None:
                    return guard
            elif action == "trigger_automation":
                guard = self._guard_automation(
                    cap, action, str(params.extra.get(Keys.automation_id, ""))
                )
                if guard is not None:
                    return guard

        result = self._dispatch(action, dict(params.extra))
        row_key = _LIST_ROW_KEYS.get(action)
        if (
            row_key is not None
            and result.status == "success"
            and isinstance(result.body, dict)
            and not result.body.get(row_key)
        ):
            return ToolResult.no_results(action=action)
        return result

    def _guard_entity(self, cap: "_Capability", action: str, entity_id: str) -> "ToolResult | None":
        entities = self._live_entities(cap, prefix=None)
        if entity_id in entities:
            return None
        return ToolResult.err(
            f"No Home Assistant entity matches {entity_id!r}.",
            code="unknown-entity",
            hint=self._closest_hint(entity_id, entities, "list_devices"),
            valid=self._closest(entity_id, entities),
            action=action,
        )

    def _guard_automation(self, cap: "_Capability", action: str, automation_id: str) -> "ToolResult | None":
        automations = self._live_entities(cap, prefix="automation.")
        if automation_id in automations:
            return None
        return ToolResult.err(
            f"No Home Assistant automation matches {automation_id!r}.",
            code="unknown-automation",
            hint=self._closest_hint(automation_id, automations, "list_automations"),
            valid=self._closest(automation_id, automations),
            action=action,
        )

    def _connected_capability(self) -> "_Capability | None":
        from capabilities import load_capabilities

        mp = self.mp
        cap = load_capabilities(mp.config.user_id).get(self.CAPABILITY_KEY) if mp is not None else None
        if cap is None or not cap.is_connected():
            return None
        return cast("_Capability", cap)

    @staticmethod
    def _live_entities(cap: "_Capability", *, prefix: str | None) -> list[str]:
        tool_map = {cast(str, t["name"]): t["handler"] for t in cap.get_tools()}
        handler = cast("Callable[..., dict[str, object]]", tool_map["list_devices"])
        result = handler({"limit": 1000})
        devices = cast(list[dict[str, object]], result.get("devices", [])) if isinstance(result, dict) else []
        ids = [cast(str, d.get("entity_id", "")) for d in devices if d.get("entity_id")]
        if prefix is not None:
            ids = [eid for eid in ids if eid.startswith(prefix)]
        return ids

    @staticmethod
    def _closest(needle: str, candidates: list[str]) -> tuple[str, ...]:
        import difflib

        needle_l = needle.lower()
        substring = [c for c in candidates if needle_l in c.lower() or c.lower() in needle_l]
        rest = [c for c in candidates if c not in substring]
        rest_ranked = sorted(
            rest,
            key=lambda c: difflib.SequenceMatcher(None, needle_l, c.lower()).ratio(),
            reverse=True,
        )
        return tuple((substring + rest_ranked)[:_MAX_CANDIDATES])

    @classmethod
    def _closest_hint(cls, needle: str, candidates: list[str], list_action: str) -> str:
        closest = cls._closest(needle, candidates)
        if closest:
            return f"closest matches: {', '.join(closest)} — re-issue with an exact id."
        return f"call {cls.NAME} with action={list_action} to see the real ids."
