# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0


from __future__ import annotations

import json
import logging
from pathlib import Path
from typing import TYPE_CHECKING

from abilities._result import ToolResult
from models.tool_call import ToolCall

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor

logger = logging.getLogger(__name__)

_TARGET_KEYS = ("source", "path", "url")


def read_guard(
    mp: "MessageProcessor | None", target: Path,
) -> ToolResult | None:
    if mp is None or (target.is_file() and target.stat().st_size == 0):
        return None
    if mp.turn_id < 0:
        logger.warning("read guard: processor has no allocated turn — guard bypassed")
        return None

    from abilities.edit_file import EditFileAbility  # noqa: PLC0415
    from abilities.write_file import WriteFileAbility  # noqa: PLC0415
    from abilities.read import ReadAbility  # noqa: PLC0415
    from abilities.skill import SkillAbility  # noqa: PLC0415

    readers = (ReadAbility.NAME, SkillAbility.NAME)
    mutators = (WriteFileAbility.NAME, EditFileAbility.NAME)
    last_read: ToolCall | None = None
    stale_by: ToolCall | None = None
    for row in ToolCall.by_turn(mp.channel, mp.turn_id):
        is_read = row.tool_name in readers and row.state == ToolCall.DONE
        is_change = row.tool_name in mutators and row.state == ToolCall.DONE
        if not is_read and not is_change:
            continue
        row_target = _row_target(row)
        if row_target is None or row_target != target:
            continue
        if is_read:
            last_read, stale_by = row, None
        else:
            stale_by = row

    if last_read is None:
        return ToolResult.err(
            f"You must read {target} before modifying it.",
            code="read-required",
            hint=f"call the '{ReadAbility.NAME}' tool on {target} first, then retry",
        )

    if stale_by is not None:
        return ToolResult.err(
            f"{target} has changed since you last read it — your own "
            f"'{stale_by.tool_name}' call modified it earlier in this turn.",
            code="read-required",
            hint=f"call the '{ReadAbility.NAME}' tool on {target} again to see the "
                 "current content, then retry",
        )

    return None


def _row_target(row: ToolCall) -> Path | None:
    from abilities.skill import SkillAbility  # noqa: PLC0415

    try:
        params = json.loads(row.params)
    except (json.JSONDecodeError, TypeError):
        return None
    if not isinstance(params, dict):
        return None
    if row.tool_name == SkillAbility.NAME:
        from services import skill_service  # noqa: PLC0415

        name = params.get("name")
        if not isinstance(name, str) or not name:
            return None
        skill = skill_service.find(name)
        return skill.file.resolve() if skill is not None else None
    raw = next((params[k] for k in _TARGET_KEYS if params.get(k)), None)
    if not isinstance(raw, str):
        return None
    try:
        return Path(raw).expanduser().resolve()
    except (ValueError, OSError):
        return Path(raw)
