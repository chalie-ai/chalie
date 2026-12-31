# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from enum import Enum

from abilities._result import ToolResult


class PlanTaskStatus(str, Enum):
    """A task's or goal's lifecycle state, and the tolerant parser both param bags share."""

    TODO        = "todo"
    IN_PROGRESS = "in_progress"
    DONE        = "done"
    CANCELLED   = "cancelled"

    @property
    def closed(self) -> bool:
        return self in (PlanTaskStatus.DONE, PlanTaskStatus.CANCELLED)

    @classmethod
    def values(cls) -> tuple[str, ...]:
        return tuple(status.value for status in cls)

    @classmethod
    def parse(cls, raw: object) -> PlanTaskStatus | None:
        folded = raw.strip().lower().replace("-", "_").replace(" ", "_") if isinstance(raw, str) else ""
        return cls(folded) if folded in cls.values() else None

    @classmethod
    def require(cls, params: dict[str, object], key: str) -> PlanTaskStatus | ToolResult:
        raw = params.get(key)
        status = cls.parse(raw)
        if status is None:
            return ToolResult.err(f"Unknown status: {raw!r}.", code="invalid-status", valid=cls.values())
        return status
