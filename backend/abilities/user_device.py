from typing import TYPE_CHECKING, ClassVar, cast

from abilities._ability import Ability
from abilities._result import ToolResult
from configs.enums.ability_category import AbilityCategory
from contracts.params.param_bag import ParamBag
from contracts.params.user_device_params_bag import UserDeviceParamsBag
from services.locale_service import stored_timezone
from services.telemetry_service import TelemetryService

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor


class UserDeviceAbility(Ability[UserDeviceParamsBag]):
    PARAMS: ClassVar[type[ParamBag] | None] = UserDeviceParamsBag
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = (
        "device", "battery", "network", "screen", "location", "timezone",
        "where am i", "time zone",
    )
    NAME: ClassVar[str] = "user_device"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.INFORMATION

    _PARAMETERS: ClassVar[dict[str, object]] = {"type": "object", "properties": {}}

    def get_summary(self) -> str:
        return (
            "Returns the full telemetry snapshot from the latest client heartbeat: "
            "where the user is (location, time zone), their device, network, battery, "
            "screen and display preferences, plus locale, language and currency. "
            "Takes no parameters."
        )

    def get_examples(self) -> list[str]:
        return [
            "where am I right now?",
            "what time zone am I in?",
            "what device am I using right now?",
            "is my battery running low?",
            "am I on wifi or mobile data?",
            "will a wide table fit on my screen?",
            "am I in dark mode?",
            "is my laptop charging?",
        ]

    def get_search_tooltip(self) -> str:
        return "Returns the user's device, location and telemetry snapshot"

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: UserDeviceParamsBag) -> ToolResult:
        mp = cast("MessageProcessor", self.mp)
        snapshot = TelemetryService.read(mp.config.user_id).as_dict()
        payload = {key: value for key, value in snapshot.items()
                   if not key.startswith("_") and key not in ("timezone", "saved_at")}
        if zone := stored_timezone(mp.config.user_id):
            payload["timezone"] = zone
        if not payload:
            return ToolResult.no_results(
                hint="No heartbeat from the user's interface yet; device info arrives once it is open.",
            )
        return ToolResult.ok(payload)