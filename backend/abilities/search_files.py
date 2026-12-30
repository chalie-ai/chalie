import os
import re
from collections import deque
from collections.abc import Generator, Sequence
from fnmatch import fnmatch
from pathlib import Path
from typing import ClassVar, cast

from abilities._ability import Ability
from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.search_files_params_bag import (
    SearchFilesGlobParams,
    SearchFilesGrepParams,
    SearchFilesParamsBag,
)
from services.file_index_service import FileIndexService
from services.text_extractor import detect_mime_type
from configs.enums.ability_category import AbilityCategory

_FILES_PER_PAGE = 50
_MATCHES_PER_PAGE = 25
_MAX_RESULTS = 5000
_BINARY_SNIFF_BYTES = 8192
_DOCUMENT_LIMIT = 50
_SKIP_PREFIXES = ("/proc", "/sys", "/dev")

_NARROW_HINT = "Narrow the directory or tighten the pattern for complete results."


class SearchFilesAbility(Ability[SearchFilesParamsBag]):
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {
        "glob": (Keys.query,),
        "grep": (Keys.query,),
    }

    PARAMS: ClassVar[type[ParamBag] | None] = SearchFilesParamsBag
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ("find files", "file search", "locate files", "grep")
    NAME: ClassVar[str] = "search_files"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.FILE_OPERATIONS

    def get_summary(self) -> str:
        from abilities.read import ReadAbility  # noqa: PLC0415

        return (
            "Locate files on disk, live: by name (glob) or by the text inside "
            "them (grep). grep also finds the stored documents Chalie has read "
            "the text out of — DOCX, PPTX, Markdown and plain text — by that "
            "text; images and PDFs are found by name only. Searches your home "
            "directory unless you pass a directory. "
            f"Use in conjunction with the `{ReadAbility.NAME}` "
            "tool to then get a located file's contents into context."
        )

    def get_examples(self) -> list[str]:
        return [
            "find all yaml files under config",
            "where is the message_processor file",
            "search the backend for files containing 'PolicyService'",
            "list every markdown doc under docs/",
            "grep for 'TODO' in my notes folder",
            "which file defines _FIND_TOOLS_GUARDRAILS",
            "find the document that mentions 'quarterly report'",
            "which of my notes talks about the kitchen renovation",
        ]

    def get_search_tooltip(self) -> str:
        return "Find files by name or content"

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.action: {
                "type": "string",
                "enum": ["glob", "grep"],
                "description": (
                    "'glob' = find files by name or pattern (e.g. '*.py', "
                    "'**/test_*.yaml'). 'grep' = find text inside files: a "
                    "literal string or a Python regex, matched line by line "
                    "(a pattern that is not a valid regex is matched as plain "
                    "text, and binary files are skipped); it also lists stored "
                    "text documents (DOCX, PPTX, Markdown, plain text) under the "
                    "directory whose extracted text contains every word of the "
                    "query. Images and PDFs are matched by name only."
                ),
            },
            Keys.query: {
                "type": "string",
                "description": (
                    "For 'glob': a filename or glob pattern (e.g. '*.md', "
                    "'**/*.log', 'config.*'). For 'grep': the string or regex "
                    "to search file contents for."
                ),
            },
            Keys.directory: {
                "type": "string",
                "description": (
                    "Optional path to search under — a directory, or a single "
                    "file to search just that file. Defaults to your home "
                    "directory (~). Pass a narrower path when you can for "
                    "faster results; pass '/' to search the whole disk. "
                    "Absolute path or ~-prefixed home-relative path."
                ),
            },
            Keys.page: {
                "type": "integer",
                "description": (
                    "Which page of results to return (1-based, defaults to 1). "
                    "glob returns 50 files per page, grep 25 matched lines per "
                    "page; when more pages exist the result says so — call "
                    "again with the next page to read more."
                ),
            },
            Keys.context_lines: {
                "type": "integer",
                "description": (
                    "Grep only. Number of lines to show above AND below "
                    "each matched line, carried on each row's 'context' field. "
                    "Defaults to 5. Maximum 20."
                ),
            },
        },
        "required": [Keys.action, Keys.query],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: SearchFilesParamsBag) -> ToolResult:
        if isinstance(params, SearchFilesGlobParams):
            return self._search("glob", params.query, params.directory, params.page, 0)
        if isinstance(params, SearchFilesGrepParams):
            return self._search("grep", params.query, params.directory, params.page, params.context_lines)
        return ToolResult.err(
            f"Unknown {SearchFilesAbility.NAME} params bag: {type(params).__name__}.",
            code="unknown-action",
            valid=("glob", "grep"),
        )

    def _search(self, action: str, query: str, directory: str, page: int, context_lines: int) -> ToolResult:
        root = self._resolve_directory(directory)
        if isinstance(root, ToolResult):
            return root
        literal = False
        if action == "glob":
            results, truncated = _do_glob(root, query)
        else:
            pattern, literal = _compile(query)
            results, truncated = _do_grep(root, pattern, context_lines)
        documents: list[str] = []
        if action == "grep":
            live_files = {cast(dict[str, object], row)["file"] for row in results}
            root_str = str(root)
            for path in FileIndexService().search(query, limit=_DOCUMENT_LIMIT):
                real = os.path.realpath(path)
                inside = real == root_str or real.startswith(root_str + os.sep)
                if inside and real not in live_files and _is_text_document(real):
                    documents.append(real)
        return _paginate(action, results, page, truncated, documents, literal)

    def _resolve_directory(self, directory: str) -> "Path | ToolResult":
        root_str = directory or "~"
        try:
            root = Path(os.path.expanduser(root_str)).resolve()
        except (OSError, RuntimeError) as exc:
            return ToolResult.err(
                f"Invalid directory {root_str!r}: {str(exc)[:120]}",
                code="directory-not-found",
                hint="pass an absolute path or a ~-prefixed home-relative path.",
            )
        if not root.exists():
            return ToolResult.err(
                f"Directory not found: {root}",
                code="directory-not-found",
                hint="pass a directory that exists; an absolute path is safest.",
            )
        return root


def _is_text_document(path: str) -> bool:
    mime = detect_mime_type(path)
    return not (mime.startswith("image/") or mime == "application/pdf")


def _compile(query: str) -> "tuple[re.Pattern[str], bool]":
    try:
        return re.compile(query), False
    except re.error:
        return re.compile(re.escape(query)), True


def _paginate(
    action: str,
    results: Sequence[object],
    page: int,
    truncated: bool,
    documents: list[str],
    literal: bool = False,
) -> ToolResult:
    total = len(results)
    if not total and not documents:
        empty = "No files found." if action == "glob" else "No matches found."
        return ToolResult.ok(empty, count=0, page=1, page_count=1)

    per_page = _FILES_PER_PAGE if action == "glob" else _MATCHES_PER_PAGE
    page_count = max(1, (total + per_page - 1) // per_page)
    page = min(page, page_count)
    start = (page - 1) * per_page
    shown = results[start : start + per_page]

    key = "files" if action == "glob" else "matches"
    body: dict[str, object] = {key: shown}

    notes: list[str] = []
    if literal:
        notes.append("The query is not a valid Python regex, so it was matched as literal text.")
    if page_count > 1:
        notes.append(
            "Result list is too large to fit in 1 response, use the `page` "
            "parameter to view more results. You are currently on page "
            f"{page} from {page_count} pages"
        )
    if documents and page == 1:
        body["documents"] = documents
        notes.append(
            "'documents' lists stored text documents (DOCX, PPTX, Markdown, plain "
            "text) whose extracted text contains every word of the query."
        )
    if truncated:
        notes.append(_NARROW_HINT)
    if notes:
        body["note"] = " ".join(notes)

    return ToolResult.ok(body, count=total, page=page, page_count=page_count, truncated=truncated)


def _skip(path: str) -> bool:
    return any(path == p or path.startswith(p + os.sep) for p in _SKIP_PREFIXES)


def _iter_files(root: Path) -> Generator[str, None, None]:
    if os.path.isfile(root):
        yield str(root)
        return
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = [d for d in dirnames if not _skip(os.path.join(dirpath, d))]
        if _skip(dirpath):
            continue
        for name in filenames:
            fp = os.path.join(dirpath, name)
            if os.path.isfile(fp):
                yield fp


def _do_glob(root: Path, pattern: str) -> tuple[list[object], bool]:
    matches: list[tuple[float, str]] = []
    recursive = "**" in pattern or "/" in pattern
    base = str(root) if root.is_dir() else os.path.dirname(str(root))
    truncated = False
    for fp in _iter_files(root):
        if recursive:
            if not (fnmatch(os.path.relpath(fp, base), pattern) or fnmatch(fp, pattern)):
                continue
        elif not fnmatch(os.path.basename(fp), pattern):
            continue
        try:
            mtime = os.path.getmtime(fp)
        except OSError:
            continue
        matches.append((mtime, fp))
        if len(matches) >= _MAX_RESULTS:
            truncated = True
            break

    matches.sort(key=lambda t: t[0], reverse=True)
    return [p for _, p in matches], truncated


def _do_grep(root: Path, pattern: "re.Pattern[str]", context_lines: int) -> tuple[list[object], bool]:
    files_with_hits: list[tuple[float, list[object]]] = []
    total = 0
    truncated = False
    for fp in _iter_files(root):
        rows = _grep_file(fp, pattern, context_lines, _MAX_RESULTS - total)
        if not rows:
            continue
        try:
            mtime = os.path.getmtime(fp)
        except OSError:
            mtime = 0.0
        files_with_hits.append((mtime, rows))
        total += len(rows)
        if total >= _MAX_RESULTS:
            truncated = True
            break

    files_with_hits.sort(key=lambda t: t[0], reverse=True)
    return [row for _m, rows in files_with_hits for row in rows], truncated


def _is_binary(fp: str) -> bool:
    try:
        with open(fp, "rb") as fh:
            return b"\x00" in fh.read(_BINARY_SNIFF_BYTES)
    except OSError:
        return True


def _grep_file(
    fp: str, pattern: "re.Pattern[str]", context_lines: int, budget: int
) -> list[object]:
    if budget <= 0 or _is_binary(fp):
        return []
    rows: list[object] = []
    before: "deque[str]" = deque(maxlen=context_lines)
    open_rows: list[dict[str, object]] = []
    try:
        with open(fp, encoding="utf-8", errors="replace") as fh:
            pos = 0
            for i, raw in enumerate(fh):
                line_start = pos
                pos += len(raw)
                text = raw.rstrip()
                still_open: list[dict[str, object]] = []
                for m in open_rows:
                    cast("list[str]", m["_after"]).append(text)
                    if len(cast("list[str]", m["_after"])) >= context_lines:
                        rows.append(_finalize(m, context_lines))
                    else:
                        still_open.append(m)
                open_rows = still_open
                if pattern.search(raw):
                    m = {
                        "file": fp, "line": i + 1, "text": text, "offset": line_start,
                        "_before": list(before), "_after": [],
                    }
                    if context_lines > 0:
                        open_rows.append(m)
                    else:
                        rows.append(_finalize(m, context_lines))
                    if len(rows) + len(open_rows) >= budget:
                        break
                before.append(text)
            for m in open_rows:
                rows.append(_finalize(m, context_lines))
    except OSError:
        return rows[:budget]
    return rows[:budget]


def _finalize(m: dict[str, object], context_lines: int) -> dict[str, object]:
    row: dict[str, object] = {
        "file": m["file"], "line": m["line"], "offset": m["offset"], "text": m["text"],
    }
    if context_lines > 0:
        row["context"] = "\n".join(
            cast("list[str]", m["_before"]) + [cast(str, m["text"])] + cast("list[str]", m["_after"])
        )
    return row
