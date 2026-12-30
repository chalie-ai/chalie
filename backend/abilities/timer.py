from typing import ClassVar

from abilities._ability import Ability
from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.timer_params_bag import (
    MAX_DURATION_SECONDS,
    MIN_DURATION_SECONDS,
    TimerParamsBag,
)
from configs.enums.ability_category import AbilityCategory
from services.locale_service import get_timezone_name


class TimerAbility(Ability[TimerParamsBag]):
    SYSTEM = True

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {
        "": (Keys.title_, Keys.duration_seconds),
    }

    PARAMS: ClassVar[type[ParamBag] | None] = TimerParamsBag
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ("countdown", "set timer", "alarm")
    NAME: ClassVar[str] = "timer"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.PRODUCTIVITY

    def get_summary(self) -> str:
        return "Start a live countdown timer with a title — renders an in-chat card with pause, stop, and an alarm when it ends."

    def get_examples(self) -> list[str]:
        return [
            "start a 25 minute focus timer",
            "set a 10 minute timer for the pasta",
            "ring me in 5 minutes",
            "kick off a 90 second breath hold",
            "start a 1 hour deep work block",
            "remind me in 15 minutes the laundry is ready",
        ]

    def get_search_tooltip(self) -> str:
        return "countdown timer"

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.title_: {
                "type": "string",
                "description": "Short label for the timer (max 80 chars). E.g. 'Focus block', 'Pasta', 'Breath hold'.",
            },
            Keys.duration_seconds: {
                "type": "integer",
                "description": "Total countdown length in seconds. Must be between 1 and 86400 (24 hours).",
                "minimum": MIN_DURATION_SECONDS,
                "maximum": MAX_DURATION_SECONDS,
            },
        },
        "required": [Keys.title_, Keys.duration_seconds],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: TimerParamsBag) -> ToolResult:
        title = params.title
        duration_seconds = params.duration_seconds

        if len(title) > 80:
            title = title[:80]

        payload = {
            "title": title,
            "duration_seconds": duration_seconds,
        }
        return ToolResult.ok(payload, rich=payload)

    @classmethod
    def enrich_rich_payload(cls, payload: dict[str, object], user_id: int) -> dict[str, object]:
        """Invoked by rich_media_parser._enrich_payload when a card is serialized."""
        return {**payload, "time_zone": get_timezone_name(user_id)}
