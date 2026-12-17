from __future__ import annotations

import logging
from typing import TYPE_CHECKING, cast

from flask import g
from flask.typing import ResponseReturnValue

from api.endpoint import DocumentedResponse, Endpoint
from exceptions import NotFoundError
from api.response.capabilities import CapabilityDetailResponse, CapabilitySummaryResponse

if TYPE_CHECKING:
    from collections.abc import Mapping
    from typing import Protocol

    class _Capability(Protocol):
        def get_manifest(self) -> dict[str, object]: ...
        def is_connected(self) -> bool: ...
        def unavailable_reason(self) -> str | None: ...
        def status_note(self) -> str | None: ...
        def setup_pending(self) -> bool: ...
        def setup_code(self) -> str | None: ...
        def load_credential(self, key: str) -> object: ...
        def configure(self, credentials: object) -> None: ...
        def connect(self) -> bool: ...
        def disconnect(self) -> None: ...
        def monitor(self) -> None: ...

logger = logging.getLogger(__name__)


def _load_caps() -> "Mapping[str, object]":
    from capabilities import load_capabilities
    return load_capabilities(cast(int, g.user_id))


def _get_last_sync_at(cap_id: str) -> str | None:
    try:
        from models.tool_config import ToolConfig
        return ToolConfig.get_value(cast(int, g.user_id), cap_id, f"{cap_id}:last_sync_at")
    except Exception as exc:  # noqa: BLE001
        logger.warning("[capabilities] Could not read last_sync_at for '%s': %s", cap_id, exc)
        return None


def _manifest(cap: "_Capability", cap_id: str) -> dict[str, object]:
    manifest = cap.get_manifest()
    manifest.setdefault("name", cap_id)
    manifest.setdefault("version", "")
    manifest.setdefault("providers", [])
    return manifest


def _summary_dto(cap_id: str, cap: "_Capability") -> CapabilitySummaryResponse:
    manifest = _manifest(cap, cap_id)
    unavailable_reason = cap.unavailable_reason()
    return CapabilitySummaryResponse(
        id=cap_id,
        name=cast(str, manifest["name"]),
        version=cast(str, manifest["version"]),
        description=cast("str | None", manifest.get("description")),
        available=unavailable_reason is None,
        unavailable_reason=unavailable_reason,
        connected=cap.is_connected(),
        status_note=cap.status_note(),
        setup_code=cap.setup_code(),
        last_sync_at=_get_last_sync_at(cap_id),
        providers=cast("list[str]", manifest["providers"]),
        fields=cast("list[dict[str, object]] | None", manifest.get("fields")),
    )


class CapabilitiesEndpoint(Endpoint):
    """Read view for the capability registry — no create/delete surface."""

    response_dto = {
        "get_all": DocumentedResponse(CapabilitySummaryResponse, listing=True),
        "get": DocumentedResponse(CapabilityDetailResponse),
    }

    def get_all(self, page: int = 1, limit: int = 20) -> ResponseReturnValue:
        caps = _load_caps()
        items = [_summary_dto(cap_id, cast("_Capability", cap)) for cap_id, cap in caps.items()]
        total = len(items)
        start = (page - 1) * limit
        return CapabilitySummaryResponse.listing(
            items[start : start + limit], page=page, limit=limit, total=total
        )

    def get(self, id: int | str) -> ResponseReturnValue:
        cap_id = cast(str, id)
        caps = _load_caps()
        if cap_id not in caps:
            raise NotFoundError(f"Capability not found: {cap_id}")

        cap = cast("_Capability", caps[cap_id])
        manifest = _manifest(cap, cap_id)
        fields = cast("list[dict[str, object]]", manifest.get("fields") or [])

        config: dict[str, object] = {}
        if cap.is_connected():
            for field in fields:
                if field.get("type") == "password":
                    continue
                key = f"{cap_id}:{field['name']}"
                val = cap.load_credential(key)
                if val is not None:
                    config[cast(str, field["name"])] = val == "1" if field.get("type") == "checkbox" else val

        return CapabilityDetailResponse(
            id=cap_id,
            name=cast(str, manifest["name"]),
            version=cast(str, manifest["version"]),
            connected=cap.is_connected(),
            last_sync_at=_get_last_sync_at(cap_id),
            config=config,
        ).single()
