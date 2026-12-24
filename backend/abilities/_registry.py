import importlib
import logging
import re
import threading
from typing import TYPE_CHECKING, cast

from abilities._ability import Ability
from abilities._agents import AgentAbility
from abilities._delegate import DelegateAbility
from abilities._mcp_ability import _MCPAbility
from services.file_mapper_service import FileMapperService

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

logger = logging.getLogger(__name__)

_lock = threading.RLock()
_registry: dict[str, Ability] | None = None


def _load() -> dict[str, Ability]:
    abilities_dir = FileMapperService.get_abilities_path()
    for path in sorted(abilities_dir.glob("*.py")):
        if path.name.startswith("_"):
            continue
        module_name = f"abilities.{path.stem}"
        importlib.import_module(module_name)
    result: dict[str, Ability] = {}
    for subclass in _all_concrete_subclasses(Ability):
        instance = subclass()
        name = getattr(instance, "NAME", None)
        if not isinstance(name, str) or not name:
            raise ValueError(
                f"Ability {subclass.__name__} has no valid NAME; "
                "must be a non-empty string"
            )
        if name in result:
            raise ValueError(
                f"Duplicate ability NAME '{name}' in {subclass.__name__} "
                f"and {result[name].__class__.__name__}"
            )
        if instance.DISCOVERABLE and instance.CATEGORY is None:
            raise ValueError(
                f"Ability '{name}' ({subclass.__name__}) is DISCOVERABLE but "
                "declares no CATEGORY; every discoverable ability must set one "
                "so it renders under a heading in the find_tools menu"
            )
        result[name] = instance
    return result


def _all_concrete_subclasses(cls: type[object]) -> list[type]:
    seen: set[type] = set()
    out: list[type] = []

    def _walk(node: type[object]) -> None:
        for sub in node.__subclasses__():
            if sub in seen:
                continue
            seen.add(sub)
            if getattr(sub, "_SYNTHETIC", False):
                continue
            if not getattr(sub, "__abstractmethods__", None):
                out.append(sub)
            _walk(sub)

    _walk(cls)
    return out


def _get_registry() -> dict[str, Ability]:
    global _registry
    if _registry is not None:
        return _registry
    with _lock:
        if _registry is None:
            _registry = _load()
    return _registry


class AbilityRegistry:
    """Registry of every dispatchable Ability subclass: the inventory, the dispatch
    lookup, and the names ``find_tools`` may surface."""

    @staticmethod
    def get(name: str) -> Ability:
        return _get_registry()[name]

    @staticmethod
    def all() -> list[Ability]:
        return list(_get_registry().values())

    @staticmethod
    def is_watchable_delegate(name: str) -> bool:
        return isinstance(_get_registry().get(name), DelegateAbility)

    @classmethod
    def discoverable_names(cls, spawns_subagents: bool = True) -> set[str]:
        return {
            name for name, ability in _get_registry().items()
            if ability.DISCOVERABLE
            and (spawns_subagents or not cls.is_barred_from_subagents(name))
        }

    @staticmethod
    def is_barred_from_subagents(name: str) -> bool:
        template = _get_registry().get(name)
        if isinstance(template, DelegateAbility):
            return not template.OPEN_TO_SUBAGENTS
        return isinstance(template, AgentAbility)

    @classmethod
    def discovery_aliases(cls, spawns_subagents: bool = True) -> dict[str, str]:
        out: dict[str, str] = {}
        for ability in _get_registry().values():
            if not ability.DISCOVERABLE:
                continue
            if not spawns_subagents and cls.is_barred_from_subagents(ability.NAME):
                continue
            for alias in (ability.NAME, *ability.SEARCHABLE_AS):
                norm = re.sub(r"[^a-z0-9]+", " ", alias.lower()).strip()
                if not norm:
                    continue
                existing = out.get(norm)
                if existing is not None and existing != ability.NAME:
                    raise RuntimeError(
                        f"Ability alias collision: abilities '{existing}' and "
                        f"'{ability.NAME}' both normalize to alias "
                        f"'{norm}'"
                    )
                out[norm] = ability.NAME
        return out

    @staticmethod
    def build_tools(mp: "MessageProcessor | None") -> list[dict[str, object]]:
        active = list(getattr(mp, "active_tools", None) or [])
        registry = _get_registry()

        seen: set[str] = set()
        result: list[dict[str, object]] = []
        for name in active:
            if name in seen:
                continue
            seen.add(name)

            if name.startswith("_mcp_"):
                ability: Ability = _MCPAbility(name, mp=mp)
                if cast("_MCPAbility", ability).remote_schema() is None:
                    logger.warning(
                        "[AbilityRegistry.build_tools] No MCP schema for '%s'", name
                    )
                    continue
            else:
                template = registry.get(name)
                if template is None:
                    logger.warning(
                        "[AbilityRegistry.build_tools] No ability registered for '%s'",
                        name,
                    )
                    continue
                ability = type(template)(mp=mp)

            result.append(ability.get_input_schema())

        return result


def _reset_for_tests() -> None:
    global _registry
    _registry = None
