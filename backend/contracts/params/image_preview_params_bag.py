from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag


@dataclass(frozen=True, slots=True)
class ImagePreviewParamsBag(ParamBag):
    """``url`` — a local path or an http(s) URL to an image, required."""

    url: str

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        url = cls.require_str(params, Keys.url)
        if isinstance(url, ToolResult):
            return url
        return cls(url=url)
