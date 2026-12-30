from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class ImagePreviewParamsBag(ParamBag):
    """``file_path`` — a local path or an http(s) URL to an image, required."""

    file_path: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        file_path = cls.require_str(params, Keys.file_path)
        if isinstance(file_path, ToolResult):
            return file_path
        return cls(file_path=file_path)
