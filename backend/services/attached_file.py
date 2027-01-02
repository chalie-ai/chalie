# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from dataclasses import dataclass, field

from services.llm_clients import media

_IN_CONTEXT = {
    "image": "Image in context — {label}",
    "video": "Video in context — {label}",
}
_DROPPED = {
    "image": "Image dropped (over this model's limit of {limit} images per request) — {label}",
    "video": "Video dropped (over this model's limit of {limit} videos per request) — {label}",
}


@dataclass(eq=False)
class AttachedFile:
    """One image or video a turn shows the model."""

    payload: dict[str, object] | None
    label: str = ""
    call_id: int | None = None
    sent: bool = False
    dropped_over: int | None = None
    kind: str = field(init=False)

    def __post_init__(self) -> None:
        self.kind = "video" if self.payload is not None and media.is_video(self.payload) else "image"

    def drop(self, limit: int) -> None:
        self.payload = None
        self.dropped_over = limit

    @property
    def line(self) -> str:
        if not self.label:
            return ""
        if self.dropped_over is None:
            return _IN_CONTEXT[self.kind].format(label=self.label)
        return _DROPPED[self.kind].format(label=self.label, limit=self.dropped_over)
