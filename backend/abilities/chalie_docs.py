
from __future__ import annotations

import difflib
from typing import TYPE_CHECKING, ClassVar

if TYPE_CHECKING:
    from typing import TypedDict

    class _DocsMeta(TypedDict, total=False):
        source: str
        version: str
        failed_sources: str

import requests

from abilities._ability import Ability
from abilities._result import READ_CAP_CHARS, ToolResult, download
from configs.enums.param_key import Keys
from contracts.params.chalie_docs_params_bag import ChalieDocsParamsBag
from contracts.params.param_bag import ParamBag
from services.app_version import get_version
from services.text_reader import TextReader
from exceptions import NoReadableContent
from configs.enums.ability_category import AbilityCategory

_QUERY_URLS: dict[str, list[str]] = {
    "basics": [
        "https://chalie.ai/guide/getting-started/",
        "https://chalie.ai/how-it-works/",
    ],
    "tools": [
        "https://chalie.ai/abilities/",
    ],
    "releases": [
        "https://chalie.ai/releases/",
    ],
    "code-base": [
        "https://github.com/chalie-ai/chalie",
    ],
}


class ChalieDocsAbility(Ability[ChalieDocsParamsBag]):
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.query,)}
    NAME: ClassVar[str] = "chalie_docs"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.INFORMATION

    PARAMS: ClassVar[type[ParamBag] | None] = ChalieDocsParamsBag

    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ("chalie documentation", "own documentation", "harness documentation", "self reference", "about chalie")

    def get_summary(self) -> str:
        return "Look up Chalie's own documentation — what it is, its tools, release history, or codebase."

    def get_examples(self) -> list[str]:
        return [
            "what is chalie",
            "how does chalie work",
            "what tools does chalie have",
            "show me the latest chalie release notes",
            "where is the chalie source code",
            "tell me about chalie's capabilities",
        ]

    def get_search_tooltip(self) -> str:
        return "chalie documentation and self-reference"

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.query: {
                "type": "string",
                "enum": ["basics", "tools", "releases", "code-base"],
                "description": (
                    "basics — what Chalie is and how it works. "
                    "tools — available tools and capabilities. "
                    "releases — version history and changelogs. "
                    "code-base — source code repository."
                ),
            },
        },
        "required": [Keys.query],
    }

    def run(self, params: ChalieDocsParamsBag) -> ToolResult:
        query = params.query.strip().lower()
        urls = _QUERY_URLS.get(query)
        if not urls:
            close = difflib.get_close_matches(query, _QUERY_URLS, n=1)
            hint = f"choose one of: {', '.join(_QUERY_URLS)}."
            if close:
                hint = f"did you mean '{close[0]}'? {hint}"
            return ToolResult.err(
                f"Unknown documentation query '{query}'.",
                code="doc-not-found",
                hint=hint,
                valid=tuple(_QUERY_URLS),
            )

        sections: list[str] = []
        failed: list[str] = []
        for url in urls:
            try:
                text = TextReader(url).get_value()
            except (NoReadableContent, requests.RequestException):
                failed.append(url)
                continue
            sections.append(f"=== {url} ===\n\n{text.strip()}")

        if not sections:
            return ToolResult.err(
                f"Could not fetch the Chalie documentation for '{query}'.",
                code="fetch-failed",
                hint="the documentation site may be unreachable — try again shortly",
                source=" & ".join(urls),
            )

        body = "\n\n".join(sections)
        if len(body) > READ_CAP_CHARS:
            body = download(body, "chalie_docs")
        meta: "_DocsMeta" = {
            "source": " & ".join(urls),
            "version": get_version(),
        }
        if failed:
            meta["failed_sources"] = " & ".join(failed)
        return ToolResult.ok(body, **meta)
