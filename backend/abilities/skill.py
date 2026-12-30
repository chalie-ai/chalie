from __future__ import annotations

from typing import ClassVar

from abilities._ability import Ability
from abilities._result import ToolResult
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.skill_params_bag import SkillParamsBag
from services import skill_service


class SkillAbility(Ability[SkillParamsBag]):
    """Reads one Agent Skill whole: its SKILL.md and where it was read from."""

    NAME: ClassVar[str] = "skill"
    PARAMS: ClassVar[type[ParamBag] | None] = SkillParamsBag
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ("read skill", "agent skill")
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.PRODUCTIVITY

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.name_: {
                "type": "string",
                "description": "The skill's name, e.g. `create-skill`.",
            },
        },
        "required": [Keys.name_],
    }

    def get_summary(self) -> str:
        return "Read an Agent Skill by name: its whole SKILL.md and the path it was read from."

    def get_examples(self) -> list[str]:
        return [
            "read the create-skill skill",
            "open the skill named car-repair",
            "load the instructions of a related skill",
            "what does the pdf skill say to do?",
        ]

    def get_search_tooltip(self) -> str:
        return "Read an Agent Skill"

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: SkillParamsBag) -> ToolResult:
        skill = skill_service.find(params.name)
        if skill is None:
            names = tuple(found.name for found in skill_service.all_skills())
            return ToolResult.err(
                f"No skill named '{params.name}'.",
                code="not-found",
                hint="pass one of the installed skill names.",
                valid=names,
            )
        text = skill.file.read_text(encoding="utf-8", errors="replace")
        return ToolResult.ok(f"Read from: {skill.file.resolve()}\n\n{text}")
