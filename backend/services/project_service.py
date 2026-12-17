from __future__ import annotations

import sqlite3

from exceptions.exception import ProjectRefused
from models.project import Project

_MAX_NAME_CHARS = 40

_UNNAMED = "Give the project a name."
_NAME_TOO_LONG = "That name is too long. Try a shorter one."
_BAD_COLOUR = "Pick one of the preset colours."
NAME_TAKEN = "A project with that name already exists."


class ProjectService:
    """The project-create rules and the insert behind them."""

    @staticmethod
    def create(user_id: int, name: str | None, colour: str | None) -> Project:
        stripped = (name or "").strip()
        if not stripped:
            raise ProjectRefused(_UNNAMED, 422)
        if len(stripped) > _MAX_NAME_CHARS:
            raise ProjectRefused(_NAME_TOO_LONG, 422)
        if colour is None or colour not in Project.COLOURS:
            raise ProjectRefused(_BAD_COLOUR, 422)
        try:
            return Project.create(name=stripped, colour=colour, user_id=user_id)
        except sqlite3.IntegrityError:
            raise ProjectRefused(NAME_TAKEN, 409) from None
