
from __future__ import annotations

import json
from dataclasses import dataclass, field
from hashlib import sha256
from pathlib import Path
from typing import TYPE_CHECKING

from configs.enums.param_key import Keys
from services.tmp_storage import new_tmp_path

if TYPE_CHECKING:
    from collections.abc import Mapping, Sequence

_SCALAR = (str, int, float, bool)


def truncate(
    text: str, limit: int, *, words: bool = False, suffix: str = ""
) -> tuple[str, bool]:
    if limit < 0:
        raise ValueError("truncate limit must be >= 0")
    units: "str | list[str]" = text.split() if words else text
    if len(units) <= limit:
        return (" ".join(units) if words else text), False
    kept = " ".join(units[:limit]) if words else text[:limit]
    return kept + suffix, True


READ_CAP_CHARS = 5_000


def payload_text(payload: "str | Mapping[str, object] | Sequence[object]") -> str:
    if isinstance(payload, str):
        return payload
    return json.dumps(payload, ensure_ascii=False, separators=(",", ":"))


def _line_per_line(value: object) -> object:
    if isinstance(value, str) and "\n" in value:
        return value.split("\n")
    if isinstance(value, list):
        return [_line_per_line(item) for item in value]
    if isinstance(value, dict):
        return {key: _line_per_line(item) for key, item in value.items()}
    return value


def download(payload: "str | Mapping[str, object] | Sequence[object]", name: str) -> str:
    from abilities.read import ReadAbility  # noqa: PLC0415

    text = payload if isinstance(payload, str) else json.dumps(
        _line_per_line(payload), ensure_ascii=False, indent=2,
    )
    path = new_tmp_path(f"{name}_{sha256(text.encode()).hexdigest()[:16]}.md")
    Path(path).write_text(text, encoding="utf-8")
    return (
        f"Result is too large. Result saved at {path}. Use {ReadAbility.NAME} again with "
        f"{Keys.offset} and {Keys.length} to read it in smaller chunks."
    )


@dataclass(frozen=True, slots=True)
class ToolResult:

    status: str
    body: "str | Mapping[str, object] | Sequence[object]"
    meta: "dict[str, object]" = field(default_factory=dict)
    code: str | None = None
    hint: str | None = None
    valid: tuple[str, ...] = ()
    rich: "dict[str, object] | None" = None

    def __post_init__(self) -> None:
        if self.status not in ("success", "error"):
            raise ValueError(
                f"ToolResult.status must be 'success' or 'error', got {self.status!r}"
            )
        if not isinstance(self.body, (str, dict, list)):
            raise TypeError(
                f"ToolResult.body must be str | dict | list, got {type(self.body).__name__}"
            )
        if not isinstance(self.meta, dict):
            raise TypeError("ToolResult.meta must be a dict")
        for k, v in self.meta.items():
            if not isinstance(k, str):
                raise TypeError(f"ToolResult.meta keys must be str, got {k!r}")
            if not isinstance(v, _SCALAR):
                raise TypeError(
                    f"ToolResult.meta[{k!r}] must be a scalar (str/int/float/bool), "
                    f"got {type(v).__name__}"
                )
        if not isinstance(self.valid, tuple):
            raise TypeError("ToolResult.valid must be a tuple")
        if self.rich is not None and not isinstance(self.rich, dict):
            raise TypeError("ToolResult.rich must be a dict or None")
        if self.status == "error" and not self.code:
            raise ValueError("an error ToolResult must carry a non-empty code")
        if self.status == "success" and self.code is not None:
            raise ValueError("a success ToolResult must not carry a code")

    @classmethod
    def ok(cls, body: "str | Mapping[str, object] | Sequence[object]", *, rich: "dict[str, object] | None" = None, **meta: object) -> "ToolResult":
        return cls(status="success", body=body, meta=dict(meta), rich=rich)

    @classmethod
    def no_results(cls, *, hint: str | None = None, **meta: object) -> "ToolResult":
        return cls.err("No results found.", code="no-results", hint=hint, valid=(), **meta)

    @classmethod
    def err(
        cls,
        message: str,
        *,
        code: str,
        hint: str | None = None,
        valid: tuple[str, ...] = (),
        **meta: object,
    ) -> "ToolResult":
        return cls(
            status="error",
            body=message,
            meta=dict(meta),
            code=code,
            hint=hint,
            valid=tuple(valid),
        )

    @classmethod
    def not_found(cls, target: Path) -> ToolResult:
        return cls.err(
            f"No such file or directory: {target}",
            code="not-found",
            hint="pass an absolute path to an existing file or directory.",
        )

    @classmethod
    def permission_denied(cls, verb: str, target: Path, exc: PermissionError, *, hint: str) -> ToolResult:
        return cls.err(f"Permission denied {verb} {target}: {exc}", code="permission-denied", hint=hint)

    @classmethod
    def path_os_error(cls, verb: str, target: Path, exc: OSError, *, code: str, hint: str) -> ToolResult:
        return cls.err(f"Could not {verb} {target}: {exc}", code=code, hint=hint)
