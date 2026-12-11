from __future__ import annotations

import re


def haystack(text: str) -> str:
    return " ".join(text.split()).lower()


def mentions(term: str, text: str) -> bool:
    return term in text and re.search(r"(?<!\w)" + re.escape(term) + r"(?!\w)", text) is not None
