# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from collections.abc import Callable

from abilities._result import swap_result
from services.attached_file import AttachedFile


class TurnConversation:
    """The messages one turn sends the model, each with the images and videos it carries."""

    def __init__(self, limit_of: Callable[[str], int]) -> None:
        self._limit_of = limit_of
        self._entries: list[tuple[dict[str, object], list[AttachedFile]]] = []
        self._opening: list[AttachedFile] = []
        self._waiting: list[AttachedFile] = []

    def __bool__(self) -> bool:
        return bool(self._entries)

    def open(self, content: str, image: dict[str, object] | None) -> None:
        files = [] if image is None else [AttachedFile(image)]
        self._entries = [({"role": "user", "content": content}, files + self._opening)]
        self._opening = []

    def reopen(self) -> None:
        self._opening = [file for _, files in self._entries[:1] for file in files if file.label]
        self._waiting = self._pending()
        self._entries = []

    def append(self, message: dict[str, object]) -> None:
        self._entries.append((message, []))

    def attach(self, file: AttachedFile) -> None:
        (self._waiting if self._entries else self._opening).append(file)

    def compose(self) -> list[dict[str, object]]:
        if self._waiting:
            self._entries.append(({"role": "user", "content": ""}, self._waiting))
            self._waiting = []
        for kind in ("image", "video"):
            self._drop_over_limit(kind)
        return [self._rendered(message, files) if files else message for message, files in self._entries]

    def carries_new_file(self) -> bool:
        return any(not file.sent for file in self._carried())

    def mark_sent(self) -> None:
        for file in self._carried():
            file.sent = True

    def drop_unsent_looks(self) -> list[int]:
        unsent = {
            file: file.call_id for file in self._carried() if not file.sent and file.call_id is not None
        }
        kept = [
            (message, [file for file in files if file not in unsent]) for message, files in self._entries
        ]
        self._entries = [
            (message, files) for message, files in kept
            if files or message["role"] != "user" or message["content"]
        ]
        return list(unsent.values())

    def rewrite(self, old: str, new: str) -> None:
        for message, _ in self._entries:
            message["content"] = swap_result(str(message["content"]), old, new)

    def fold(self, exchange: list[dict[str, object]]) -> None:
        if not self._entries:
            return
        self._waiting = self._pending()
        self._entries = [
            self._entries[0],
            *((message, []) for message in exchange),
            *(entry for entry in self._entries[1:] if entry[0]["role"] == "user" and not entry[1]),
        ]

    def _pending(self) -> list[AttachedFile]:
        return [
            file for _, files in self._entries[1:] for file in files
            if file.payload is not None and not file.sent
        ] + self._waiting

    def _carried(self) -> list[AttachedFile]:
        return [file for _, files in self._entries for file in files if file.payload is not None]

    def _drop_over_limit(self, kind: str) -> None:
        carried = [file for file in self._carried() if file.kind == kind]
        if not carried:
            return
        limit = self._limit_of(kind)
        for file in carried[:max(len(carried) - limit, 0)]:
            file.drop(limit)

    @staticmethod
    def _rendered(message: dict[str, object], files: list[AttachedFile]) -> dict[str, object]:
        lines = [str(message["content"]), *(file.line for file in files)]
        payloads = [file.payload for file in files if file.payload is not None]
        rendered = message | {"content": "\n".join(line for line in lines if line)}
        return rendered | {"images": payloads} if payloads else rendered
