from __future__ import annotations

from typing import ClassVar

from flask.typing import ResponseReturnValue

from api.endpoint import DocumentedResponse, Endpoint
from api.response.agents import AgentResponse
from api.response.response import Response
from models.agent import Agent
from services.agent_service import AgentService


class AgentsEndpoint(Endpoint):
    """The agents resource: the running and waiting rows not archived."""

    cookie_only_methods: ClassVar[frozenset[str]] = frozenset({"get_all"})

    response_dto = {"get_all": DocumentedResponse(AgentResponse, listing=True)}

    def get_all(self, page: int = 1, limit: int = 20) -> ResponseReturnValue:
        active = [agent for agent in Agent.active() if not AgentService.archived(agent)]
        start = (page - 1) * limit
        dtos = [AgentResponse.model_validate(AgentService.view(agent)) for agent in active[start:start + limit]]
        return Response.listing(dtos, page=page, limit=limit, total=len(active))
