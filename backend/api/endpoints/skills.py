from __future__ import annotations

from flask.typing import ResponseReturnValue

from api.endpoint import DocumentedResponse, Endpoint
from api.response.response import Response
from api.response.skills import SkillResponse
from services import skill_service


class SkillsEndpoint(Endpoint):
    """The installed Agent Skills, listed by name."""

    response_dto = {"get_all": DocumentedResponse(SkillResponse, listing=True)}

    def get_all(self, page: int = 1, limit: int = 20) -> ResponseReturnValue:
        skills = sorted(skill_service.all_skills(), key=lambda skill: skill.name)
        start = (page - 1) * limit
        rows = [
            SkillResponse(name=skill.name, description=skill.description)
            for skill in skills[start:start + limit]
        ]
        return Response.listing(rows, page=page, limit=limit, total=len(skills))
