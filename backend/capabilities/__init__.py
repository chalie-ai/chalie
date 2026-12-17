import importlib
import logging
from typing import TYPE_CHECKING, Callable, cast

import yaml

from models.user import User
from services.file_mapper_service import FileMapperService

if TYPE_CHECKING:
    from capabilities.base import AbstractCapability

logger = logging.getLogger(__name__)

_capability_classes: "dict[str, Callable[[int], AbstractCapability]] | None" = None
_capabilities_cache: "dict[int, dict[str, AbstractCapability]]" = {}


def _discover() -> "dict[str, Callable[[int], AbstractCapability]]":
    global _capability_classes
    if _capability_classes is not None:
        return _capability_classes

    capabilities_dir = FileMapperService.get_capabilities_path()
    discovered: "dict[str, Callable[[int], AbstractCapability]]" = {}

    for subdir in sorted(capabilities_dir.iterdir()):
        if not subdir.is_dir() or subdir.name.startswith('_'):
            continue

        manifest_path = subdir / "manifest.yaml"
        if not manifest_path.exists():
            continue

        capability_id = subdir.name
        try:
            with manifest_path.open("r", encoding="utf-8") as fh:
                manifest = yaml.safe_load(fh)

            capability_id = manifest.get("id", subdir.name)
            entry_class_name = manifest["entry_class"]

            module_path = f"capabilities.{subdir.name}.capability"
            module = importlib.import_module(module_path)
            cls = cast(
                "Callable[[int], AbstractCapability]",
                getattr(module, entry_class_name),
            )

            discovered[capability_id] = cls
            logger.info(
                "Loaded capability '%s' from %s (class=%s)",
                capability_id,
                subdir.name,
                entry_class_name,
            )

        except Exception as exc:
            logger.error(
                "Failed to load capability '%s' from %s: %s",
                capability_id,
                subdir.name,
                exc,
                exc_info=True,
            )

    logger.info(
        "Capability discovery complete: %d capability(ies) loaded — %s",
        len(discovered),
        list(discovered.keys()) if discovered else "none",
    )
    _capability_classes = discovered
    return _capability_classes


def load_capabilities(user_id: int) -> "dict[str, AbstractCapability]":
    instances = _capabilities_cache.setdefault(user_id, {})
    for capability_id, cls in _discover().items():
        if capability_id not in instances:
            instances[capability_id] = cls(user_id)
    return instances


def connect_account(user_id: int) -> tuple[int, int]:
    connected = 0
    total = 0
    for cap_id, cap in load_capabilities(user_id).items():
        total += 1
        if cap.is_connected():
            connected += 1
            continue
        try:
            cap.connect()
        except Exception as exc:
            logger.warning(
                "Failed to auto-connect capability '%s' for account %d: %s",
                cap_id,
                user_id,
                exc,
            )
            continue
        if cap.is_connected():
            connected += 1
            logger.info(
                "Auto-connected capability '%s' for account %d", cap_id, user_id
            )
    return connected, total


def connect_all_accounts() -> tuple[int, int]:
    connected = 0
    total = 0
    for user in User.ordered():
        if user.id is None or user.active != 1:
            continue
        account_id = int(user.id)
        try:
            account_connected, account_total = connect_account(account_id)
        except Exception as exc:
            logger.warning(
                "Capability connect failed for account %d: %s", account_id, exc
            )
            continue
        connected += account_connected
        total += account_total
    return connected, total


def drop_capabilities(user_id: int) -> None:
    for cap in _capabilities_cache.pop(user_id, {}).values():
        cap.disconnect()