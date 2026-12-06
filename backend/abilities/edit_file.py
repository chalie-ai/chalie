# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0


from __future__ import annotations

from difflib import SequenceMatcher
from pathlib import Path
from typing import ClassVar

from abilities._ability import Ability
from abilities._read_guard import read_guard
from abilities._result import ToolResult
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.edit_file_params_bag import EditFileParamsBag
from contracts.params.param_bag import ParamBag
from services.file_text_service import FileTextService


def _span(label: str, start: int, end: int) -> str:
    return (
        f"{label} (line {start + 1}):"
        if end - start == 1
        else f"{label} (lines {start + 1}-{end}):"
    )


def _numbered(lines: list[str], start: int, end: int) -> list[str]:
    return [f"{n}\t{lines[n - 1]}" for n in range(start + 1, end + 1)]


def _diff(path: str, old: str, new: str, edits: int) -> str:
    old_lines: list[str] = old.splitlines()
    new_lines: list[str] = new.splitlines()
    hunks: list[str] = []
    for tag, i1, i2, j1, j2 in SequenceMatcher(None, old_lines, new_lines).get_opcodes():
        if tag == "equal":
            continue
        block: list[str] = []
        block.append(_span("before", i1, i2) if i2 > i1 else f"before: nothing (inserted at line {i1 + 1})")
        block.extend(_numbered(old_lines, i1, i2))
        block.append(_span("after", j1, j2) if j2 > j1 else "after: nothing (removed)")
        block.extend(_numbered(new_lines, j1, j2))
        hunks.append("\n".join(block))
    head = f"Edited {path}: {edits} edit(s)."
    return "\n\n".join([head, *hunks]) if hunks else head


class EditFileAbility(Ability[EditFileParamsBag]):
    DISCOVERABLE: ClassVar[bool] = True
    NAME: ClassVar[str] = "edit_file"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.FILE_OPERATIONS
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ("file edit", "modify file", "replace text")

    VERBATIM: ClassVar[tuple[str, ...]] = (Keys.edits,)

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.edits, Keys.path)}

    PARAMS: ClassVar[type[ParamBag] | None] = EditFileParamsBag

    def get_summary(self) -> str:
        from abilities.read import ReadAbility  # noqa: PLC0415

        return (
            "Edit a single file with a list of literal search/replace edits — put "
            "all the changes you want in ONE call. Each ``search`` is literal, "
            "whitespace-significant, and must match the file exactly once. Edits "
            "apply in order, all or nothing: if one fails, nothing is written. The "
            "result is a before/after diff with line numbers. You MUST call the "
            f"'{ReadAbility.NAME}' tool on the target path before editing, and "
            "again after any edit of your own, so a `search` matches the file as it "
            "stands now."
        )

    def get_examples(self) -> list[str]:
        return [
            "replace the API URL in this config file",
            "update the import path in this single file",
            "swap the function name in this source file",
            "change the version string in this package file",
            "fix the typo in this documentation file",
            "update the environment variable name in this file",
            "replace the deprecated method call in this file",
            "change the configuration key in this settings file",
        ]

    def get_search_tooltip(self) -> str:
        return "Find and replace text in file"

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.path: {
                "type": "string",
                "description": "Absolute path to the single file to edit. Required.",
            },
            Keys.edits: {
                "type": "array",
                "minItems": 1,
                "description": "The edits to apply to this file, in order. All changes to a file go in this one list.",
                "items": {
                    "type": "object",
                    "properties": {
                        Keys.search: {
                            "type": "string",
                            "description": "The exact literal text to find. Whitespace-significant; must appear exactly once in the file as it stands after the earlier edits.",
                        },
                        Keys.replace_: {
                            "type": "string",
                            "description": "The replacement text. Whitespace-significant. An empty string deletes the matched text.",
                        },
                    },
                    "required": [Keys.search, Keys.replace_],
                },
            },
        },
        "required": [Keys.path, Keys.edits],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: EditFileParamsBag) -> ToolResult:
        if not Path(params.path).is_absolute():
            return ToolResult.err(
                f"path must be an absolute path, got {params.path!r}.",
                code="invalid-path",
            )

        target = Path(params.path)
        if not target.exists():
            from abilities.read import ReadAbility  # noqa: PLC0415

            return ToolResult.err(
                f"{params.path} does not exist.",
                code="not-found",
                hint=f"check the path with the {ReadAbility.NAME} tool.",
            )

        if target.is_dir():
            return ToolResult.err(
                f"{params.path} is a directory, not a file.",
                code="invalid-path",
                hint="point path at a single file.",
            )

        refusal = read_guard(self.mp, target.resolve(), refuse_partial=False)
        if refusal is not None:
            return refusal

        try:
            raw = FileTextService.read_raw(target)
        except UnicodeDecodeError:
            return ToolResult.err(
                f"{params.path} is not valid UTF-8 and cannot be edited.",
                code="decode-error",
                hint="re-save the file as UTF-8 first; an anchored edit must not rewrite bytes it cannot decode.",
            )

        ending = FileTextService.detect_ending(raw)
        if ending == "mixed":
            return ToolResult.err(
                f"{params.path} mixes \\r\\n and \\n line endings and cannot be edited without rewriting unrelated lines.",
                code="mixed-line-endings",
                hint="normalize the file to a single line ending, re-read it, then edit it.",
            )

        content = FileTextService.normalize(raw)
        edited = content
        total = len(params.edits)
        for i, edit in enumerate(params.edits, start=1):
            label = f"edit {i} of {total}: " if total > 1 else ""
            search = FileTextService.normalize(edit.search)
            replace = FileTextService.normalize(edit.replace)
            count = edited.count(search)

            if count == 0:
                return ToolResult.err(
                    f"{label}The search text was not found in the file.",
                    code="not-found",
                    hint="re-read the file — `search` must match the current content exactly, including whitespace.",
                )

            if count > 1:
                return ToolResult.err(
                    f"{label}You can only replace 1 occurrence at a time, include more of the surrounding text to make the `search` unique.",
                    code="not-unique",
                    hint=f"found {count} occurrences; include more context to make it unique.",
                )

            edited = edited.replace(search, replace, 1)

        FileTextService.write_raw(target, FileTextService.restore(edited, ending))

        return ToolResult.ok(_diff(params.path, content, edited, total))
