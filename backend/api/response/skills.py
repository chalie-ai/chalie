from __future__ import annotations

from .response import Response


class SkillResponse(Response):
    """One installed Agent Skill: its name and description."""

    name: str
    description: str
