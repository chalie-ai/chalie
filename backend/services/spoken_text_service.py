from __future__ import annotations

import re
from dataclasses import dataclass
from typing import Callable, ClassVar

from services.markup import extract_plaintext, markdown_to_html

_FENCE_RE = re.compile(r"^[ \t]*```[^\n]*$", re.MULTILINE)
_MD_IMAGE_RE = re.compile(r"!\[[^\]]*\]\([^)]*\)")
_MD_LINK_RE = re.compile(r"\[([^\]]*)\]\([^)]*\)")
_HEADING_RE = re.compile(r"^[ \t]*#{1,6}[ \t]+", re.MULTILINE)
_BLOCKQUOTE_RE = re.compile(r"^[ \t]*>[ \t]?", re.MULTILINE)
_LIST_ITEM_RE = re.compile(r"^[ \t]*(?:[-*+]|\d+\.)[ \t]+(.*)$", re.MULTILINE)
_LI_NEEDS_TERMINATOR_RE = re.compile(
    r"([^\s.!?,;:])\s*</li\s*>", re.IGNORECASE,
)
_URL_RE = re.compile(r"https?://([^\s/?#]+)\S*")
_EMOJI_RE = re.compile(
    "[\u200d\u20e3\ufe0f"
    "\u2600-\u26ff\u2700-\u27bf\u2b00-\u2bff"
    "\U0001f000-\U0001faff]+",
)
_NUMBER_RANGE_RE = re.compile(
    r"(?<![-.\w])(\d+)[ \t]*[-\u2013][ \t]*(\d+)(?![-.\w])",
)
_HASH_RE = re.compile(
    r"\b(?=[0-9a-fA-F]*[0-9])(?=[0-9a-fA-F]*[a-fA-F])[0-9a-fA-F]{7,40}\b",
)
_WS_RE = re.compile(r"\s+")


def _spoken_url(match: "re.Match[str]") -> str:
    host = match.group(1).lower()
    if host.startswith("www."):
        host = host[4:]
    return host.replace(".", " dot ")


@dataclass(frozen=True)
class SpokenRule:
    name: str
    pattern: "re.Pattern[str]"
    replacement: str | Callable[["re.Match[str]"], str]

    def apply(self, text: str) -> str:
        return self.pattern.sub(self.replacement, text)


@dataclass(frozen=True)
class SpokenStep:
    name: str
    fn: Callable[[str], str]

    def apply(self, text: str) -> str:
        return self.fn(text)


class SpokenTextService:
    """Every rule that turns a reply into the words read aloud, applied in order
    by ``speakable`` — the single place to add, drop, or reorder a rule."""

    RULES: ClassVar[tuple[SpokenRule | SpokenStep, ...]] = (
        SpokenRule("code fence", _FENCE_RE, ""),
        SpokenRule("markdown image", _MD_IMAGE_RE, ""),
        SpokenRule("markdown link", _MD_LINK_RE, r"\1"),
        SpokenRule("markdown heading", _HEADING_RE, ""),
        SpokenRule("blockquote marker", _BLOCKQUOTE_RE, ""),
        SpokenRule("list item", _LIST_ITEM_RE, r"<li>\1</li>"),
        SpokenStep("markdown to html", markdown_to_html),
        SpokenRule("list item terminator", _LI_NEEDS_TERMINATOR_RE, r"\1.</li>"),
        SpokenStep("html to plaintext", extract_plaintext),
        SpokenRule("url", _URL_RE, _spoken_url),
        SpokenRule("emoji", _EMOJI_RE, ""),
        SpokenRule("number range", _NUMBER_RANGE_RE, r"\1 to \2"),
        SpokenRule("hash", _HASH_RE, "a commit"),
    )

    @classmethod
    def speakable(cls, text: str) -> str:
        if not text:
            return ""
        spoken = text
        for rule in cls.RULES:
            spoken = rule.apply(spoken)
        return _WS_RE.sub(" ", spoken).strip()
