"""Response DTO for the projects endpoint group.

The read shape for one project: the row's ``id``, its unique ``name``, and the
``colour`` preset key the front end paints a swatch from. A project is the
person's own filing label — nothing in this shape ever reaches a prompt.
"""

from __future__ import annotations

from typing import cast

from models.project import Project

from .response import Response


class ProjectResponse(Response):
    """Read shape for one project row."""

    id: int
    name: str
    colour: str

    @classmethod
    def from_model(cls, project: Project) -> "ProjectResponse":
        """Project one :class:`~models.project.Project` into this read DTO."""
        return cls(
            id=cast(int, project.id),
            name=project.name,
            colour=project.colour,
        )
