from __future__ import annotations

import sqlite3
from typing import ClassVar, cast

from flask import g
from flask.typing import ResponseReturnValue

from api.endpoint import DocumentedResponse, Endpoint
from api.request import Request
from api.request.projects import ProjectRequest
from api.response.projects import ProjectResponse
from models.project import Project

_MAX_NAME_CHARS = 40

_UNNAMED = "Give the project a name."
_NAME_TOO_LONG = "That name is too long. Try a shorter one."
_BAD_COLOUR = "Pick one of the preset colours."
_NAME_TAKEN = "A project with that name already exists."


class Projects(Endpoint):
    """Listing and creating the person's thread labels."""

    id_type: ClassVar[type[int] | type[str]] = int

    request_dto: ClassVar[type[Request] | None] = ProjectRequest
    response_dto = {
        "get_all": DocumentedResponse(ProjectResponse, listing=True),
        "post": DocumentedResponse(
            ProjectResponse,
            extras=(
                (405, "POST only supports the create sentinel id (-1): a project is not updatable"),
                (409, _NAME_TAKEN),
            ),
        ),
    }

    def get_all(self, page: int = 1, limit: int = 20) -> ResponseReturnValue:
        items = [ProjectResponse.from_model(row) for row in Project.for_user(cast(int, g.user_id))]
        total = len(items)
        start = (page - 1) * limit
        return ProjectResponse.listing(items[start : start + limit], page=page, limit=limit, total=total)

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        if not self.is_create(id):
            return self.not_allowed()

        dto = cast(ProjectRequest, data)
        name = (dto.name or "").strip()
        if not name:
            return ProjectResponse.failure(_UNNAMED), 422
        if len(name) > _MAX_NAME_CHARS:
            return ProjectResponse.failure(_NAME_TOO_LONG), 422
        colour = dto.colour
        if colour is None or colour not in Project.COLOURS:
            return ProjectResponse.failure(_BAD_COLOUR), 422

        try:
            project = Project.create(name=name, colour=colour, user_id=cast(int, g.user_id))
        except sqlite3.IntegrityError:
            return ProjectResponse.failure(_NAME_TAKEN), 409

        return ProjectResponse.from_model(project).single(), 201