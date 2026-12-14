# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import copy
from dataclasses import replace
from pathlib import Path
from typing import ClassVar, cast

from abilities._result import ToolResult
from abilities.read import ReadAbility
from abilities.search_files import SearchFilesAbility
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from services.artifact_service import PRIVATE, PUBLIC
from services.file_mapper_service import FileMapperService

_PATH_KEYS = ("files", "documents")


def _artifact_parameters() -> dict[str, object]:
    schema = copy.deepcopy(SearchFilesAbility._PARAMETERS)
    properties = cast("dict[str, object]", schema["properties"])
    properties.pop(Keys.directory)
    return schema


def _visibility(path: object) -> str:
    return PUBLIC if Path(str(path)).parent.name == PUBLIC else PRIVATE


class ArtifactSearchAbility(SearchFilesAbility):
    """search_files pinned to the artifacts folder, every hit tagged with its visibility."""

    NAME: ClassVar[str] = "artifact_search"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.FILE_OPERATIONS

    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "artifact library",
        "search artifacts",
        "find artifact",
        "shared pages",
    )

    def get_summary(self) -> str:
        return (
            "Browse your artifacts library. An artifact is a persistent document "
            f"which the user can access. Use the `{ReadAbility.NAME}` tool to read "
            "its contents."
        )

    def get_examples(self) -> list[str]:
        return [
            "find the artifact about the sales report",
            "list my artifacts about workouts",
            "search my artifact library for 'renovation'",
            "which artifact mentions the Q3 roadmap",
            "do I have an artifact for the trip itinerary",
            "find the dashboard page I made last week",
        ]

    def get_search_tooltip(self) -> str:
        return "Search your artifact library"

    _PARAMETERS: ClassVar[dict[str, object]] = _artifact_parameters()

    def _search(
        self, action: str, query: str, directory: str, page: int, context_lines: int
    ) -> ToolResult:
        result = super()._search(action, query, directory, page, context_lines)
        if result.status != "success" or not isinstance(result.body, dict):
            return result
        body = cast("dict[str, object]", result.body)
        tagged: dict[str, object] = dict(body)
        for key in _PATH_KEYS:
            paths = body.get(key)
            if isinstance(paths, list):
                tagged[key] = [
                    {"file": str(path), "visibility": _visibility(path)} for path in paths
                ]
        rows = body.get("matches")
        if isinstance(rows, list):
            tagged["matches"] = [
                {**row, "visibility": _visibility(row.get("file"))}
                for row in rows
                if isinstance(row, dict)
            ]
        return replace(result, body=tagged)

    def _resolve_directory(self, directory: str) -> Path | ToolResult:
        root = FileMapperService.get_artifacts_path()
        root.mkdir(parents=True, exist_ok=True)
        return root
