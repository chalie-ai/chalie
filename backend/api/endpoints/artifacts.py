from __future__ import annotations

from typing import ClassVar, cast

from flask import g
from flask.typing import ResponseReturnValue

from api.endpoint import DocumentedResponse, Endpoint
from api.request import Request
from api.request.artifacts import ArtifactRequest
from api.response.artifacts import ArtifactResponse
from exceptions import NotFoundError
from services.artifact_service import ArtifactService


class Artifacts(Endpoint):
    """CRUD endpoint for the person's HTML artifacts."""

    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"get_all", "post", "delete"})
    url_token_auth: ClassVar[bool] = True
    _post_may_create: ClassVar[bool] = False
    request_dto: ClassVar[type[Request] | None] = ArtifactRequest
    response_dto = {
        "get_all": DocumentedResponse(ArtifactResponse, listing=True),
        "post": DocumentedResponse(
            ArtifactResponse,
            extras=((404, "No artifact with this name"),),
        ),
    }

    def get_all(self, page: int = 1, limit: int = 20) -> ResponseReturnValue:
        """Invoked by Endpoint dispatch for GET /api/artifacts/all"""
        items = [ArtifactResponse.from_artifact(artifact, cast(int, g.user_id)) for artifact in ArtifactService.list_all()]
        total = len(items)
        start = (page - 1) * limit
        return ArtifactResponse.listing(items[start : start + limit], page, limit, total)

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        """Invoked by Endpoint dispatch for POST /api/artifacts/<id>"""
        artifact = ArtifactService.set_visibility(cast(str, id), cast(ArtifactRequest, data).visibility)
        if artifact is None:
            raise NotFoundError("Not found")
        return ArtifactResponse.from_artifact(artifact, cast(int, g.user_id)).single()

    def delete(self, id: int | str) -> ResponseReturnValue:
        """Invoked by Endpoint dispatch for DELETE /api/artifacts/<id>"""
        if not ArtifactService.delete(cast(str, id)):
            raise NotFoundError("Not found")
        return "", 204
