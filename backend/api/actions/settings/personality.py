from __future__ import annotations

import logging
from typing import cast

from flask import g
from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.request.settings import PersonalityRequest
from api.response.settings import PersonalityResponse
from services.personality.personality_service import personality_service

logger = logging.getLogger(__name__)


class PersonalityAction(Action):
    """Action for reading/writing the signed-in account's personality tuple."""

    request_dto = PersonalityRequest
    response_dto = {
        "get": DocumentedResponse(PersonalityResponse, not_found=False),
        "post": DocumentedResponse(
            PersonalityResponse,
            extras=((422, "Invalid personality tuple"),),
        ),
    }

    def get(self, id: int | str) -> ResponseReturnValue:
        user_id = cast(int, g.user_id)
        tup = personality_service.get_tuple(user_id)
        return PersonalityResponse(
            tuple=list(tup),
            voice=personality_service.get_voice(user_id),
        ).single()

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        dto = cast(PersonalityRequest, data)
        try:
            voice = personality_service.set_tuple(
                cast(int, g.user_id),
                cast("tuple[int, int, int, int, int]", tuple(dto.tuple_)),
            )
        except ValueError as exc:
            logger.warning("[SETTINGS API] Personality validation error: %s", exc)
            return PersonalityResponse.failure(str(exc)), 422
        return PersonalityResponse(tuple=dto.tuple_, voice=voice).single()
