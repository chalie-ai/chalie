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

    @classmethod
    def parse(cls, raw: object) -> PlanTaskStatus | None:
        if not isinstance(raw, str):
            return None
        folded = "".join(ch for ch in raw.lower() if ch.isalnum())
        for status in cls:
            if "".join(ch for ch in status.value if ch.isalnum()) == folded:
                return status
        return None
