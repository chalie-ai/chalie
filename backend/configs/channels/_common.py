from __future__ import annotations

from abilities.find_tools import FindToolsAbility
from abilities.mcp_manager import McpManagerAbility
from abilities.recall import Recall

DEFAULT_ALWAYS_AVAILABLE: list[str] = [
    FindToolsAbility.NAME,
    McpManagerAbility.NAME,
    Recall.NAME,
]
