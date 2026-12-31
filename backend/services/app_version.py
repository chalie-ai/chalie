from __future__ import annotations

import re

from services.file_mapper_service import FileMapperService

_VERSION_RE = re.compile(r"^(?P<core>\d+(?:\.\d+)*)(?:-(?P<pre>[0-9A-Za-z.]+))?$")

_PRE_TOKEN_RE = re.compile(r"\d+|[A-Za-z]+|\.")

VersionKey = tuple[tuple[int, ...], int, tuple[tuple[int, str | int], ...]]

APP_URL = "https://chalie.ai"


def get_version() -> str:
    path = FileMapperService.get_version_path()
    try:
        raw = path.read_text().strip()
    except FileNotFoundError as exc:
        raise FileNotFoundError(f"VERSION file is missing: {path}") from exc
    if not raw:
        raise ValueError(f"VERSION file is empty: {path}")
    return raw


def app_user_agent() -> str:
    return f"Chalie/{get_version()}"


def _pre_token(token: str) -> tuple[int, str | int]:
    return (0, int(token)) if token.isdigit() else (1, token)


def version_sort_key(version: str) -> VersionKey:
    match = _VERSION_RE.fullmatch(version.strip())
    if match is None:
        raise ValueError(f"unrecognised version format: {version!r}")
    core = tuple(int(part) for part in match.group("core").split("."))
    pre = match.group("pre")
    if pre is None:
        return (core, 1, ())
    return (core, 0, tuple(_pre_token(token) for token in _PRE_TOKEN_RE.findall(pre)))
