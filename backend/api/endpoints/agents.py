from __future__ import annotations

from typing import ClassVar, cast

from flask import g
from flask.typing import ResponseReturnValue

from api.endpoint import DocumentedResponse, Endpoint
from api.response.agents import AgentResponse
from api.response.response import Response
from models.agent import Agent
from models.thread import Thread
from services.agent_service import AgentService


class AgentsEndpoint(Endpoint):
    """The agents resource: the running rows not archived."""

    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"get_all"})

    response_dto = {"get_all": DocumentedResponse(AgentResponse, listing=True)}

    def get_all(self, page: int = 1, limit: int = 20) -> ResponseReturnValue:
        user_id = cast(int, g.user_id)
        active = [
            agent for agent in Agent.running()
            if Thread.owned(agent.spawned_by_channel, agent.spawned_in_turn, user_id) is not None
            and not AgentService.archived(agent)
        ]
        start = (page - 1) * limit
        dtos = [AgentResponse.model_validate(AgentService.view(agent)) for agent in active[start:start + limit]]
        return Response.listing(dtos, page=page, limit=limit, total=len(active))
