from __future__ import annotations

from typing import cast

from services.artifact_service import Artifact
from services.locale_service import format_date

from .response import Response


class ArtifactResponse(Response):
    """Read shape for one artifact — name, visibility, UI-formatted modified date."""

    name: str
    visibility: str
    modified: str

    @classmethod
    def from_artifact(cls, artifact: Artifact) -> "ArtifactResponse":
        return cls(
            name=artifact.name,
            visibility=artifact.visibility,
            modified=cast(str, format_date(artifact.modified, for_ui=True)),
        )
