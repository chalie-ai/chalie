# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0


from __future__ import annotations

import pytest

from abilities._registry import AbilityRegistry
from abilities._result import ToolResult

pytestmark = pytest.mark.unit

_CASES: dict[str, tuple[ToolResult, str]] = {
    "find_tools": (
        ToolResult.ok({"injected": [{"name": "calendar"}], "not_found": []}),
        "`calendar` is now available and can be called.",
    ),
    "mcp_manager": (
        ToolResult.ok({"id": "x", "name": "weather", "url": "h", "connected": True}),
        "`weather` is now available. Call `mcp_tools` with action `list`",
    ),
    "review_tool_calls": (
        ToolResult.ok([{"iter": 1}], anchor="2026-04-07T14:30:00+00:00"),
        "`review_transcript(date_time=2026-04-07T14:30:00+00:00)`",
    ),
}


@pytest.mark.parametrize("name", sorted(_CASES))
def test_dynamic_override_echoes_live_value_from_result(name: str) -> None:
    representative, must_contain = _CASES[name]
    ability = next(a for a in AbilityRegistry.all() if a.NAME == name)
    nudge = ability.get_follow_up(representative)
    assert must_contain in nudge, f"{name} nudge dropped its live value: {nudge!r}"
