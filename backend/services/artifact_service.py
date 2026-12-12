from __future__ import annotations

import os
import re
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path
from string import Template

from services.file_mapper_service import FileMapperService

PRIVATE = "private"
PUBLIC = "public"
VISIBILITIES = (PRIVATE, PUBLIC)

_NAME_RE = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]{0,99}")
_SUFFIX = ".html"


@dataclass(frozen=True)
class Artifact:
    name: str
    path: Path
    visibility: str
    modified: datetime


class ArtifactService:
    """Filesystem store for artifacts: data/artifacts/<visibility>/<name>.html."""

    @classmethod
    def name_of(cls, raw: str) -> str:
        name = Path(raw).name
        if name.endswith(_SUFFIX):
            name = name[: -len(_SUFFIX)]
        if not _NAME_RE.fullmatch(name):
            raise ValueError("invalid artifact name")
        return name

    @classmethod
    def find(cls, raw: str) -> Artifact | None:
        try:
            name = cls.name_of(raw)
        except ValueError:
            return None
        for visibility in VISIBILITIES:
            path = cls._path(name, visibility)
            if path.is_file():
                return cls._artifact(name, visibility, path)
        return None

    @classmethod
    def create_if_missing(cls, raw: str) -> Artifact:
        existing = cls.find(raw)
        if existing is not None:
            return existing
        name = cls.name_of(raw)
        path = cls._path(name, PRIVATE)
        path.parent.mkdir(parents=True, exist_ok=True)
        template = Template(FileMapperService.get_artifact_template_path().read_text(encoding="utf-8"))
        path.write_text(template.substitute(title=name), encoding="utf-8")
        return cls._artifact(name, PRIVATE, path)

    @classmethod
    def set_visibility(cls, raw: str, visibility: str) -> Artifact | None:
        if visibility not in VISIBILITIES:
            raise ValueError("invalid artifact visibility")
        existing = cls.find(raw)
        if existing is None:
            return None
        if existing.visibility == visibility:
            return existing
        path = cls._path(existing.name, visibility)
        path.parent.mkdir(parents=True, exist_ok=True)
        os.replace(existing.path, path)
        return cls._artifact(existing.name, visibility, path)

    @classmethod
    def delete(cls, raw: str) -> bool:
        existing = cls.find(raw)
        if existing is None:
            return False
        existing.path.unlink()
        return True

    @classmethod
    def list_all(cls) -> list[Artifact]:
        artifacts = [
            cls._artifact(path.stem, visibility, path)
            for visibility in VISIBILITIES
            for path in FileMapperService.get_artifacts_path(visibility).glob(f"*{_SUFFIX}")
            if path.is_file()
        ]
        return sorted(artifacts, key=lambda artifact: artifact.modified, reverse=True)

    @classmethod
    def _path(cls, name: str, visibility: str) -> Path:
        return FileMapperService.get_artifacts_path(visibility, f"{name}{_SUFFIX}")

    @classmethod
    def _artifact(cls, name: str, visibility: str, path: Path) -> Artifact:
        modified = datetime.fromtimestamp(path.stat().st_mtime, tz=timezone.utc)
        return Artifact(name=name, path=path, visibility=visibility, modified=modified)
