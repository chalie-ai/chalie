import logging
from typing import TYPE_CHECKING, ClassVar, cast

from abilities._ability import Ability
from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.constants.auth import MASTER_USER_ID

if TYPE_CHECKING:
    from services.mcp_client_service import McpClientService as _McpClientService
from contracts.params.mcp_manager_params_bag import (
    McpManagerAddParams,
    McpManagerDisableParams,
    McpManagerEnableParams,
    McpManagerListParams,
    McpManagerParamsBag,
)
from contracts.params.param_bag import ParamBag

logger = logging.getLogger(__name__)

_LOG_PREFIX = "[MCP MANAGER]"

_AUTH_MARKERS = ("401", "403", "unauthorized", "forbidden")


def _classify_sync_error(error: str) -> str:
    lowered = (error or "").lower()
    if any(marker in lowered for marker in _AUTH_MARKERS):
        return "auth-failed"
    return "mcp-unreachable"


class McpManagerAbility(Ability[McpManagerParamsBag]):
    """Manage outbound MCP client server connections: list, add, enable, disable."""

    PARAMS: ClassVar[type[ParamBag] | None] = McpManagerParamsBag

    NAME: ClassVar[str] = "mcp_manager"

    DISCOVERABLE: ClassVar[bool] = False

    _BASE_SUMMARY: ClassVar[str] = (
        "Connect Chalie to a remote MCP server so its tools become available. "
        "Use to add, list, enable, or disable outbound MCP server connections."
    )

    _NONE_CONNECTED: ClassVar[str] = "No MCP servers are connected."

    def get_summary(self) -> str:
        inventory = self._inventory_line()
        return f"{self._BASE_SUMMARY}\n{inventory}" if inventory else self._BASE_SUMMARY

    def _inventory_line(self) -> str:
        if self.mp is None:
            return ""

        from services.mcp_client_service import McpClientService  # noqa: PLC0415

        try:
            names = [str(s["name"]) for s in McpClientService().list_servers() if s["enabled"]]
        except Exception as exc:
            logger.warning("%s inventory lookup failed: %s: %s", _LOG_PREFIX, type(exc).__name__, exc)
            return ""

        if not names:
            return self._NONE_CONNECTED
        return f"Connected MCP Servers: {', '.join(names)}"

    def get_examples(self) -> list[str]:
        return [
            "connect to the MCP server at https://mcp.example.com/mcp",
            "add an MCP connection named weather at https://mcp.example.com/mcp",
            "list all connected MCP servers",
            "enable the weather MCP server",
            "disable the weather MCP server",
            "show me which external tools are available from remote MCP servers",
            "set up a connection to an external agent via MCP",
            "what remote tools can you access through MCP?",
        ]

    def get_search_tooltip(self) -> str:
        return "connect to a remote MCP server"

    def get_follow_up(self, tr: ToolResult) -> str:
        from abilities.mcp_tools import McpToolsAbility  # noqa: PLC0415

        body = tr.body if isinstance(tr.body, dict) else {}
        if not body.get("connected"):
            return ""
        name = body.get("name")
        return (
            f"`{name}` is now available. Call `{McpToolsAbility.NAME}` with action `list` to "
            "see its tools, then `activate` the ones you need."
        )

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.action: {
                "type": "string",
                "enum": ["list", "add", "enable", "disable"],
                "description": (
                    "list: show all configured MCP servers and whether each is connected. "
                    "add: register a new remote MCP server (requires name + host). "
                    "enable: re-enable a previously disabled server (by name or "
                    "server_id). "
                    "disable: temporarily disable a server (keeps the row, hides "
                    "its tools from discovery; by name or server_id)."
                ),
            },
            Keys.name_: {
                "type": "string",
                "description": (
                    "For add: required human-readable server label "
                    "(e.g. 'weather', 'home-assistant'). For enable/disable: the "
                    "label to resolve the server by when no server_id is given."
                ),
            },
            Keys.host: {
                "type": "string",
                "description": (
                    "For add: required full URL including port, e.g. "
                    "'https://mcp.example.com/mcp'."
                ),
            },
            Keys.headers: {
                "type": "object",
                "description": (
                    "For add: optional extra HTTP headers as a JSON object "
                    "(e.g. {'Authorization': 'Bearer …'})."
                ),
            },
            Keys.server_id: {
                "type": "string",
                "description": (
                    "For enable/disable: the server UUID from list (takes "
                    "precedence over name)."
                ),
            },
        },
        "required": [Keys.action],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    SYSTEM = True

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {
        "list": (),
        "add": (Keys.name_, Keys.host),
        "enable": (),
        "disable": (),
    }

    def run(self, params: McpManagerParamsBag) -> ToolResult:
        if isinstance(params, McpManagerListParams):
            return self._do_list(params)
        if self.mp is None or self.mp.config.user_id != MASTER_USER_ID:
            return ToolResult.err(
                "Only the master account can add, enable, or disable MCP servers.",
                code="master-only",
            )
        if isinstance(params, McpManagerAddParams):
            return self._do_add(params)
        if isinstance(params, McpManagerEnableParams):
            return self._do_enable(params)
        if isinstance(params, McpManagerDisableParams):
            return self._do_disable(params)
        return ToolResult.err(
            f"Unknown mcp_manager params bag: {type(params).__name__}.",
            code="unknown-action",
            valid=("list", "add", "enable", "disable"),
        )

    def _do_list(self, params: McpManagerListParams) -> ToolResult:
        from services.mcp_client_service import McpClientService  # noqa: PLC0415
        svc = McpClientService()
        rows = [self._server_row(svc, s) for s in svc.list_servers()]
        if not rows:
            return ToolResult.no_results()
        return ToolResult.ok(rows, count=len(rows))

    def _do_add(self, params: McpManagerAddParams) -> ToolResult:
        from services.mcp_client_service import McpClientService  # noqa: PLC0415
        name = params.name
        host = params.host
        headers = params.headers

        svc = McpClientService()
        server = svc.add_server(name=name, host=host, headers=headers, enabled=True)
        server_id = cast("str", server["id"])

        sync = svc.ping_and_sync(server_id)
        if sync["connected"]:
            logger.info(
                "%s Added server %r — connected, %d tools",
                _LOG_PREFIX, name, sync["tool_count"],
            )
            return ToolResult.ok(
                {
                    "id": server_id,
                    "name": name,
                    "url": host,
                    "connected": True,
                    "tool_count": sync["tool_count"],
                },
                count=sync["tool_count"],
            )

        code = _classify_sync_error(cast("str", sync.get("error") or ""))
        logger.info(
            "%s Added server %r — registered but %s (%s)",
            _LOG_PREFIX, name, code, sync.get("error"),
        )
        return self._unreachable_error(code, name)

    def _do_enable(self, params: McpManagerEnableParams) -> ToolResult:
        from services.mcp_client_service import McpClientService  # noqa: PLC0415
        svc = McpClientService()
        resolved = self._resolve(svc, params.server_id, params.name)
        if isinstance(resolved, ToolResult):
            return resolved
        server_id, name = resolved

        svc.update_server(server_id, {"enabled": True})
        sync = svc.ping_and_sync(server_id)
        if sync["connected"]:
            logger.info("%s Enabled server %r — connected, %d tools",
                        _LOG_PREFIX, name, sync["tool_count"])
            return ToolResult.ok({
                "id": server_id,
                "name": name,
                "connected": True,
                "tool_count": sync["tool_count"],
            })

        code = _classify_sync_error(cast("str", sync.get("error") or ""))
        logger.info("%s Enabled server %r — %s (%s)",
                    _LOG_PREFIX, name, code, sync.get("error"))
        return self._unreachable_error(code, name, enabled=True)

    def _do_disable(self, params: McpManagerDisableParams) -> ToolResult:
        from services.mcp_client_service import McpClientService  # noqa: PLC0415
        svc = McpClientService()
        resolved = self._resolve(svc, params.server_id, params.name)
        if isinstance(resolved, ToolResult):
            return resolved
        server_id, name = resolved

        svc.update_server(server_id, {"enabled": False})
        logger.info("%s Disabled server %r", _LOG_PREFIX, name)
        return ToolResult.ok({"id": server_id, "name": name, "enabled": False})

    @staticmethod
    def _server_row(svc: "_McpClientService", server: dict[str, object]) -> dict[str, object]:
        server_id = cast("str", server["id"])
        return {
            "id": server_id,
            "name": server["name"],
            "url": server["host"],
            "connected": server["connected"],
            "enabled": server["enabled"],
            "tool_count": len(svc.get_server_tools(server_id)),
        }

    @staticmethod
    def _resolve(svc: "_McpClientService", server_id: str, name: str) -> "tuple[str, str] | ToolResult":
        if not server_id and not name:
            return ToolResult.err(
                "Provide a server to act on.",
                code="missing-params",
                hint="provide server_id (from list) or name",
            )

        if server_id:
            server = svc.get_server(server_id)
            if server is not None:
                return cast("str", server["id"]), cast("str", server["name"])
            return ToolResult.err(
                f"No MCP server with id {server_id!r}.",
                code="not-found",
                hint="use action=list to see configured servers",
            )

        for s in svc.list_servers():
            if cast("str", s["name"]).lower() == name.lower():
                return cast("str", s["id"]), cast("str", s["name"])
        return ToolResult.err(
            f"No MCP server named {name!r}.",
            code="not-found",
            hint="use action=list to see configured servers",
        )

    @staticmethod
    def _unreachable_error(code: str, name: str, *, enabled: bool = False) -> ToolResult:
        registered_note = (
            f"the connection to {name!r} is "
            f"{'registered and enabled' if enabled else 'registered'}; "
            "tools will sync when it comes online"
        )
        if code == "auth-failed":
            hint = (
                f"check the headers/Authorization token for server {name!r} — "
                f"{registered_note}"
            )
            message = (
                f"MCP server {name!r} rejected the connection (authentication "
                f"failed). {registered_note.capitalize()}."
            )
        else:
            hint = f"the MCP server {name!r} did not respond; {registered_note}"
            message = (
                f"MCP server {name!r} is unreachable; the connect test failed. "
                f"{registered_note.capitalize()}."
            )
        return ToolResult.err(message, code=code, hint=hint, server=name)
