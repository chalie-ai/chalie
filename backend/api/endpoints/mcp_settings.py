from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.endpoint import DocumentedResponse, Endpoint
from api.request import Request
from api.request.mcp_settings import McpSettingsUpdate
from api.response.mcp_settings import McpServerSettings
from exceptions import NotFoundError
from mcp_server.server import listener
from models.setting import Setting


class McpSettingsEndpoint(Endpoint):
    """Singleton settings record for the MCP server — no per-resource id."""

    id_type: ClassVar[type[int] | type[str]] = str
    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"get_all", "post"})
    request_dto: ClassVar[type[Request] | None] = McpSettingsUpdate
    _post_may_create: ClassVar[bool] = False
    master_only: ClassVar[bool] = True
    response_dto = {
        "get_all": DocumentedResponse(McpServerSettings, listing=True),
        "post": DocumentedResponse(extras=((404, "No per-resource id"),)),
    }

    def get_all(self, page: int = 1, limit: int = 20) -> ResponseReturnValue:
        enabled, port = listener.desired_state()
        dto = McpServerSettings(
            enabled=enabled,
            port=port,
            listening=listener.listening,
            listening_port=listener.listening_port,
            error=listener.error,
        )
        return McpServerSettings.listing([dto], page=page, limit=limit, total=1)

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        if not self.is_create(id):
            raise NotFoundError("Singleton settings record has no per-resource id")
        dto = cast(McpSettingsUpdate, data)
        if dto.enabled is not None:
            Setting.set("mcp_server_enabled", "true" if dto.enabled else "false")
        if dto.port is not None:
            Setting.set("mcp_server_port", str(dto.port))
        listener.reconcile()
        return "", 204
