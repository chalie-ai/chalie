from __future__ import annotations

from typing import ClassVar, cast

from flask import g
from flask.typing import ResponseReturnValue

from api.endpoint import DocumentedResponse, Endpoint
from api.request import Request
from api.request.projects import ProjectRequest
from api.response.projects import ProjectResponse
from exceptions.exception import ProjectRefused
from models.project import Project
from services.project_service import NAME_TAKEN, ProjectService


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
                (409, NAME_TAKEN),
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
        try:
            project = ProjectService.create(cast(int, g.user_id), dto.name, dto.colour)
        except ProjectRefused as exc:
            return ProjectResponse.failure(str(exc)), exc.status

        return ProjectResponse.from_model(project).single(), 201
