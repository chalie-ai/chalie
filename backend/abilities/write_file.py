
from typing import ClassVar

from abilities._ability import Ability
from abilities._paths import absolute_target
from abilities._read_guard import read_guard
from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.write_file_params_bag import WriteFileParamsBag
from contracts.params.param_bag import ParamBag
from services.file_mapper_service import FileMapperService
from configs.enums.ability_category import AbilityCategory


class WriteFileAbility(Ability[WriteFileParamsBag]):
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.path,)}

    VERBATIM: ClassVar[tuple[str, ...]] = (Keys.contents,)

    NAME: ClassVar[str] = "write_file"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.FILE_OPERATIONS

    PARAMS: ClassVar[type[ParamBag] | None] = WriteFileParamsBag

    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ("write file", "create file", "save file")

    def get_summary(self) -> str:
        from abilities.read import ReadAbility  # noqa: PLC0415

        base = f"Write content to a file. You MUST call the '{ReadAbility.NAME}' tool on the target path before writing."
        if self.mp is None:
            return base
        return (
            base
            + f" When creating new documents, ALWAYS create under `{FileMapperService.get_documents_path()}` unless explicitly specified by the user."
        )

    def get_examples(self) -> list[str]:
        return [
            "save this text to a file",
            "write this configuration to /etc/myapp/config.yaml",
            "create a new script file",
            "save the output to a temporary file",
            "write this JSON to a file so I can use it later",
            "overwrite the contents of that file",
        ]

    def get_search_tooltip(self) -> str:
        return "Create or Save file"

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.path: {
                "type": "string",
                "description": "Absolute path to write to.",
            },
            Keys.contents: {
                "type": "string",
                "description": (
                    "Content to write to the file. Pass an empty string to "
                    "create a 0-byte file or truncate an existing one."
                ),
            },
        },
        "required": [Keys.path, Keys.contents],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: WriteFileParamsBag) -> ToolResult:
        path_str = params.path
        contents = params.contents

        target = absolute_target(path_str)
        if isinstance(target, ToolResult):
            return target

        existed = target.exists()
        if existed:
            refusal = read_guard(self.mp, target)
            if refusal is not None:
                return refusal

        try:
            target.parent.mkdir(parents=True, exist_ok=True)
            with open(target, "w", encoding="utf-8", newline="") as f:
                f.write(contents)
            bytes_written = target.stat().st_size
        except PermissionError as exc:
            return ToolResult.permission_denied("writing to", target, exc, hint=f"you do not have write access to {target} or its parent directory.")
        except OSError as exc:
            return ToolResult.path_os_error("write to", target, exc, code="invalid-path", hint="check the path shape and that its parent can hold a file.")

        return ToolResult.ok(
            {"path": str(target), "bytes": bytes_written, "created": not existed}
        )
