from __future__ import annotations

from abilities.find_tools import FindToolsAbility
from abilities.mcp_manager import McpManagerAbility
from abilities.memory_read import MemoryRead
from abilities.memory_search import MemorySearch
from abilities.memory_write import MemoryWrite
from abilities.plan import PlanAbility

DEFAULT_ALWAYS_AVAILABLE: list[str] = [
    FindToolsAbility.NAME,
    McpManagerAbility.NAME,
    MemorySearch.NAME,
    MemoryRead.NAME,
    MemoryWrite.NAME,
]

SUBAGENT_ALWAYS_AVAILABLE: list[str] = [
    FindToolsAbility.NAME,
    MemorySearch.NAME,
    MemoryRead.NAME,
    PlanAbility.NAME,
]
