import logging
import re
from typing import ClassVar

from abilities._ability import Ability
from abilities._result import ToolResult
from abilities.bash import BashAbility
from abilities.chalie_docs import ChalieDocsAbility
from abilities.delete import DeleteAbility
from abilities.make_dir import MakeDirAbility
from abilities.timer import TimerAbility
from abilities.weather import WeatherAbility
from abilities.write_file import WriteFileAbility
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.find_tools_params_bag import FindToolsParamsBag
from contracts.params.param_bag import ParamBag

logger = logging.getLogger(__name__)


class FindToolsAbility(Ability):
    """Exact-match tool menu — one name per array entry, looked up against the
    registry's alias map."""

    PARAMS: ClassVar[type[ParamBag] | None] = FindToolsParamsBag
    NAME: ClassVar[str] = "find_tools"

    DISCOVERABLE: ClassVar[bool] = False

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.query: {
                "type": "array",
                "items": {"type": "string"},
                "description": (
                    "One tool name per entry. Names are matched exactly against "
                    "the canonical name or a declared SEARCHABLE_AS alias."
                ),
            },
        },
        "required": [Keys.query],
    }

    _INTRO: ClassVar[str] = (
        f"Use this tool (`{NAME}`) to load more tools into context so that you "
        "can perform more actions.\n"
        f"To use the `{NAME}` simply supply the list of tool names VERBATIM "
        "from the list below in the `query` parameter."
    )

    def get_summary(self) -> str:
        return f"{self._INTRO}\n\n**Available Tools**\n{self.tools_index()}"

    def get_examples(self) -> list[str]:
        from abilities.pim_agent import PimAgentAbility  # noqa: PLC0415
        from abilities.read import ReadAbility  # noqa: PLC0415
        from abilities.web_agent import WebAgentAbility  # noqa: PLC0415
        from abilities.web_fetch import WebFetchAbility  # noqa: PLC0415

        return [
            f'Check the weather — query ["{WeatherAbility.NAME}"]',
            f'Search the web — query ["{WebAgentAbility.NAME}"]',
            f'Work with files — query ["{WriteFileAbility.NAME}", "{MakeDirAbility.NAME}", "{DeleteAbility.NAME}"]',
            f'Read a file — query ["{ReadAbility.NAME}"]',
            f'Fetch a web page — query ["{WebFetchAbility.NAME}"]',
            f'Email or calendar — query ["{PimAgentAbility.NAME}"]',
            f'Set a timer — query ["{TimerAbility.NAME}"]',
            f'Run a shell command — query ["{BashAbility.NAME}"]',
            f'How Chalie works — query ["{ChalieDocsAbility.NAME}"]',
        ]

    def get_search_tooltip(self) -> str:
        return "discover available tools"

    def get_follow_up(self, tr: ToolResult) -> str:
        injected = tr.body.get("injected") if isinstance(tr.body, dict) else None
        rows = injected if isinstance(injected, list) else []
        names = [n["name"] for n in rows]
        if not names:
            return ""
        joined = ", ".join(f"`{n}`" for n in names)
        verb = "is" if len(names) == 1 else "are"
        return f"{joined} {verb} now available and can be called."

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: FindToolsParamsBag) -> ToolResult:
        rows = params.query

        from abilities._registry import AbilityRegistry

        aliases = AbilityRegistry.discovery_aliases(self._spawns_subagents())
        not_found: list[str] = []
        injected: list[str] = []

        for entry in rows:
            norm = self._normalize(entry)
            canonical = aliases.get(norm)
            if canonical is None:
                not_found.append(
                    f"'{entry}' did not match any tool name. "
                    "Pick an exact tool name from the list in this tool's description."
                )
                continue
            if canonical not in injected:
                injected.append(canonical)

        self._append_active(injected)

        body = {
            "injected": [{"name": n, "summary": self._summary_for(n)} for n in injected],
            "not_found": not_found,
        }
        if not injected:
            return ToolResult.no_results(
                hint="Pick an exact tool name from the list in this tool's description.",
                not_found=len(not_found),
            )
        if not_found:
            return ToolResult.ok(body, injected=len(injected), not_found=len(not_found))
        return ToolResult.ok(body, injected=len(injected))

    @staticmethod
    def _normalize(entry: str) -> str:
        return re.sub(r"[^a-z0-9]+", " ", entry.lower()).strip()

    def _summary_for(self, name: str) -> str:
        try:
            from abilities._registry import AbilityRegistry
            ability = AbilityRegistry.get(name)
            return ability.get_search_tooltip() or ability.get_summary() or ""
        except Exception as exc:
            logger.warning("FIND_TOOLS Summary lookup failed for %r: %s", name, exc)
            return ""

    def _spawns_subagents(self) -> bool:
        return False if self.mp is None else self.mp.config.spawns_subagents

    def tools_index(self) -> str:
        from abilities._registry import AbilityRegistry

        grouped: dict[AbilityCategory, list[str]] = {}
        for name in sorted(AbilityRegistry.discoverable_names(self._spawns_subagents())):
            try:
                ability = AbilityRegistry.get(name)
            except KeyError:
                continue
            category = ability.CATEGORY
            if category is None:
                continue
            tooltip = ability.get_search_tooltip() or ability.get_summary()
            grouped.setdefault(category, []).append(f"- `{name}`: {tooltip}")

        return "\n\n".join(
            "\n".join([f"{category.value}:", *grouped[category]])
            for category in AbilityCategory
            if category in grouped
        )
