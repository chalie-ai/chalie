from __future__ import annotations

import json
from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag

_EDITS_HINT = (
    "pass 'edits' as a JSON array of objects, e.g. "
    '[{"search":"the exact old text","replace":"the new text"}] — an empty '
    "'replace' deletes the matched text."
)


@dataclass(frozen=True, slots=True)
class EditFileEdit:

    search: str
    replace: str


@dataclass(frozen=True, slots=True)
class EditFileParamsBag(ParamBag):

    path: str
    edits: list[EditFileEdit]

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        path = cls._verbatim(params, Keys.path)
        if isinstance(path, ToolResult):
            return path
        edits = cls._edits(params)
        if isinstance(edits, ToolResult):
            return edits
        return cls(path=path, edits=edits)

    @classmethod
    def _verbatim(cls, params: dict[str, object], key: str) -> str | ToolResult:
        value = params.get(key)
        if not isinstance(value, str) or not value:
            return cls._missing(params, key)
        return value

    @staticmethod
    def _edits(params: dict[str, object]) -> list[EditFileEdit] | ToolResult:
        raw = params.get(Keys.edits)
        if isinstance(raw, str):
            try:
                raw = json.loads(raw)
            except ValueError:
                pass
        if not isinstance(raw, list) or not raw:
            return ToolResult.err(
                f"Required parameter '{Keys.edits}' must be a non-empty array.",
                code="missing-params",
                hint=_EDITS_HINT,
                valid=(Keys.edits,),
            )
        edits: list[EditFileEdit] = []
        for i, item in enumerate(raw, start=1):
            search = item.get(Keys.search) if isinstance(item, dict) else None
            replace = item.get(Keys.replace_) if isinstance(item, dict) else None
            if not isinstance(search, str) or not search:
                return ToolResult.err(
                    f"edit {i}: 'search' must be a non-empty string.",
                    code="missing-params",
                    hint=_EDITS_HINT,
                )
            if not isinstance(replace, str):
                return ToolResult.err(
                    f"edit {i}: 'replace' must be a string (an empty one deletes).",
                    code="missing-params",
                    hint=_EDITS_HINT,
                )
            edits.append(EditFileEdit(search=search, replace=replace))
        return edits
