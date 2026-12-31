# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from enum import Enum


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
