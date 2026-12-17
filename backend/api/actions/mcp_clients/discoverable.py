from __future__ import annotations

from typing import ClassVar

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.response.mcp_tool import DiscoverableTools
from services.mcp_client_service import McpClientService


class McpDiscoverable(Action):
    """Action listing every discoverable (enabled+connected) MCP tool name."""

    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"get"})
    master_only: ClassVar[bool] = True
    response_dto = {"get": DocumentedResponse(DiscoverableTools)}

    def get(self, id: int | str) -> ResponseReturnValue:
        self.require_create_sentinel(id)
        names = McpClientService().get_connected_mcp_tool_names()
        return DiscoverableTools(tools=names, count=len(names)).single()
