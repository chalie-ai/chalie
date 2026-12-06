"""SearchFilesAbility — locate files by name (glob) or by the text inside them (grep).

Cross-platform alternative to ``bash find`` / ``bash grep`` so the LLM
gets consistent behaviour across macOS, Linux, and Windows — including
mounted drives and connected storage.

Returns a sealed :class:`abilities._result.ToolResult` (never a wire envelope):

* ``glob`` success → ``{"files": [<abs path>, …]}``.
* ``grep`` success → ``{"matches": [{"file": <abs>, "line": <int>,
  "text": <line>, "context": <surrounding lines>}, …]}`` — one row per matched
  line.
* grep success may also carry ``"documents"``: stored files at or under the
  searched path whose saved text (extracted document text, or an image's
  description) contains every word of the query — from
  :class:`services.file_index_service.FileIndexService`, on page 1 only, never
  repeating a file already in ``"matches"``.
* Results are PAGINATED at 50 files (glob) / 25 matched lines (grep) per page,
  each page re-walking the tree. Pass ``page`` to walk the list; when more than
  one page exists the body carries a "use the `page` parameter … page N from M
  pages" note and ``meta page``/``page_count``.
* The walk covers the whole tree exactly like ``grep -r`` / ``find`` — there is
  no wall-clock budget. ``/proc``, ``/sys``, ``/dev`` and every non-regular file
  are still skipped so a read can never park forever on a special file, and
  grep skips binary files the way ``grep -I`` does (a file whose first 8 KiB
  hold a NUL byte is never opened line by line). Only the ``_MAX_RESULTS``
  ceiling can cut a walk short, and when it does it sets ``meta truncated=true``.
* A ``directory`` that is a FILE searches that one file: grep reads its lines,
  glob reports it when its own name matches the pattern.
* A grep pattern that is not a valid Python regex is matched as literal text,
  and the result's ``note`` says so.
* Zero hits is a SUCCESS, never an error: glob's body is "No files found." and
  grep's is "No matches found." — the same thing ``find`` and ``grep`` print.
* Bad inputs → ``err()`` with a stable kebab ``code`` (``unknown-action`` /
  ``invalid-param`` / ``empty-query`` / ``directory-not-found``).
"""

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
from configs.enums.ability_category import AbilityCategory

# One result = a file for glob, a matched line (with its context) for grep.
_FILES_PER_PAGE = 50
_MATCHES_PER_PAGE = 25
# Safety ceiling on total results gathered for one query, so a pathological
# match-dense tree (e.g. a 100MB file with a million matching lines) can never
# bloat memory or the response size. A hit sets truncated=true.
_MAX_RESULTS = 5000
# ``grep -I`` equivalent: the byte window sniffed for a NUL to recognise a
# binary file BEFORE any of it is read line by line. Without it a multi-GB disk
# image with no newlines arrives as one enormous "line" in memory.
_BINARY_SNIFF_BYTES = 8192
# Cap on stored documents (attachments, screenshots, PDFs) folded into a grep
# result — carried on page 1 only.
_DOCUMENT_LIMIT = 50
# Special filesystems whose files can block read() forever. Pruned from the walk.
_SKIP_PREFIXES = ("/proc", "/sys", "/dev")

_NARROW_HINT = "Narrow the directory or tighten the pattern for complete results."


class SearchFilesAbility(Ability[SearchFilesParamsBag]):
    # The dispatcher pre-gates these BEFORE the policy gate: an unknown action →
    # code=unknown-action with valid=(glob, grep); a present action missing
    # 'query' → a single code=missing-params error. A present-but-whitespace
    # query passes the pre-gate (the value is truthy); the bag's router rejects
    # it as empty-query before run() is reached.
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {
        "glob": (Keys.query,),
        "grep": (Keys.query,),
    }

    # The typed input contract: the dispatch seam builds the bag via
    # SearchFilesParamsBag.from_params before run() is called.
    PARAMS: ClassVar[type[ParamBag] | None] = SearchFilesParamsBag
    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ("find files", "file search", "locate files", "grep")
    NAME: ClassVar[str] = "search_files"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.FILE_OPERATIONS

    def get_summary(self) -> str:
        from abilities.bash import BashAbility  # noqa: PLC0415
        from abilities.read import ReadAbility  # noqa: PLC0415

        return (
            "Locate files on disk, live: by name (glob) or by the text inside "
            "them (grep). grep also finds documents Chalie has stored — "
            "attachments, screenshots, PDFs — by their saved text, including "
            "what is in an image. Searches your home directory unless you pass "
            "a directory. "
            f"Use this BEFORE reaching for {BashAbility.NAME} when you need to find a file you "
            f"don't already know the path of. Use in conjunction with the `{ReadAbility.NAME}` "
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
                    "documents (attachments, screenshots, PDFs) under the "
                    "directory whose saved text contains every word of the "
                    "query."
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
        # The router factory only ever yields the two leaves; the isinstance
        # chain hands _search each leaf's exact fields (glob renders no
        # context, so it passes 0).
        if isinstance(params, SearchFilesGlobParams):
            return self._search("glob", params.query, params.directory, params.page, 0)
        if isinstance(params, SearchFilesGrepParams):
            return self._search("grep", params.query, params.directory, params.page, params.context_lines)
        return ToolResult.err(
            f"Unknown search_files params bag: {type(params).__name__}.",
            code="unknown-action",
            valid=("glob", "grep"),
        )

    def _search(self, action: str, query: str, directory: str, page: int, context_lines: int) -> ToolResult:
        root = self._resolve_directory(directory)
        if isinstance(root, ToolResult):
            return root
        # A search has almost nothing that can fail: an empty tree and a pattern
        # that is not a valid Python regex both produce results-shaped output,
        # the way a plain ``grep -r`` does.
        literal = False
        if action == "glob":
            results, truncated = _do_glob(root, query)
        else:
            pattern, literal = _compile(query)
            results, truncated = _do_grep(root, pattern, context_lines)
        # Grep only: fold in the stored documents (attachments, screenshots,
        # PDFs) whose SAVED text matches. search() quotes each word itself, so
        # the raw query goes in. Paths compare resolved, like the walk's own
        # (it starts from the resolved root): only the root itself (a file root)
        # or files under it count, and a file the live walk already surfaced is
        # never repeated.
        documents: list[str] = []
        if action == "grep":
            live_files = {cast(dict[str, object], row)["file"] for row in results}
            root_str = str(root)
            for path in FileIndexService().search(query, limit=_DOCUMENT_LIMIT):
                real = os.path.realpath(path)
                inside = real == root_str or real.startswith(root_str + os.sep)
                if inside and real not in live_files:
                    documents.append(real)
        return _paginate(action, results, page, truncated, documents, literal)

    def _resolve_directory(self, directory: str) -> "Path | ToolResult":
        """The single path the walk starts from. A FILE is a legitimate root —
        it is searched as that one file, like ``grep -r PATTERN some/file`` —
        so only a genuinely missing path is an error.
        """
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


def _compile(query: str) -> "tuple[re.Pattern[str], bool]":
    """The grep pattern for *query*: a Python regex when it is one, otherwise the
    query escaped into LITERAL text — so ``sqlite3.connect(`` finds exactly that
    text instead of being refused. Returns ``(pattern, matched_literally)``.
    """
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
    # Nothing matched, and grep surfaced no stored documents either (a document
    # hit alone is a success). An empty search is a NORMAL answer, not a fault:
    # these are the words ``find`` and ``grep`` themselves print, and they come
    # back as an ordinary success so the model reads the miss and moves on.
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
            "'documents' lists files Chalie has stored (attachments, screenshots, "
            "PDFs) whose saved text contains every word of the query."
        )
    if truncated:
        notes.append(_NARROW_HINT)
    if notes:
        body["note"] = " ".join(notes)

    return ToolResult.ok(body, count=total, page=page, page_count=page_count, truncated=truncated)


def _skip(path: str) -> bool:
    return any(path == p or path.startswith(p + os.sep) for p in _SKIP_PREFIXES)


def _iter_files(root: Path) -> Generator[str, None, None]:
    """Yield the regular files under *root* — the WHOLE tree, the way ``grep -r``
    walks it — pruning ``/proc``/``/sys``/``/dev`` and every non-regular entry
    (fifo, socket, device, broken symlink) so a later read can never block
    forever on a special file. When *root* is itself a file, it is the only file
    yielded.
    """
    if os.path.isfile(root):
        yield str(root)
        return
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = [d for d in dirnames if not _skip(os.path.join(dirpath, d))]
        if _skip(dirpath):
            continue
        for name in filenames:
            fp = os.path.join(dirpath, name)
            if os.path.isfile(fp):  # follows symlinks; False for fifo/socket/dev/broken
                yield fp


def _do_glob(root: Path, pattern: str) -> tuple[list[object], bool]:
    """Return ``(paths_newest_first, truncated)`` for every name match under
    *root* — or for *root* itself, matched on its own name, when it is a file —
    capped at ``_MAX_RESULTS``.
    """
    matches: list[tuple[float, str]] = []
    recursive = "**" in pattern or "/" in pattern
    # A file root has no tree beneath it, so its PARENT is the relpath base and
    # the pattern is tried against the file's own name.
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
    """Return ``(rows_newest_file_first, truncated)`` — one row per matched line,
    over every file in the tree. Files are streamed line-by-line (never slurped
    whole), binary files are skipped, and the total is capped at ``_MAX_RESULTS``
    so a match-dense tree can't blow up memory or the response size.
    """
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
    """The ``grep -I`` rule: a file whose first ``_BINARY_SNIFF_BYTES`` hold a NUL
    byte is binary and is never searched line by line. The sniff reads one small
    block, so a multi-GB file with no newlines can never be read as one line.
    A file that cannot be opened counts as binary — it is simply skipped.
    """
    try:
        with open(fp, "rb") as fh:
            return b"\x00" in fh.read(_BINARY_SNIFF_BYTES)
    except OSError:
        return True


def _grep_file(
    fp: str, pattern: "re.Pattern[str]", context_lines: int, budget: int
) -> list[object]:
    """Stream one text file, returning at most *budget* match rows in line order;
    a binary file yields none. Memory stays bounded: the file is never read
    whole, only the last ``context_lines`` lines are held for look-behind, and
    at most ``context_lines`` rows are open for look-ahead at any moment.
    """
    if budget <= 0 or _is_binary(fp):
        return []
    rows: list[object] = []
    before: "deque[str]" = deque(maxlen=context_lines)  # maxlen=0 → look-behind off
    open_rows: list[dict[str, object]] = []
    try:
        with open(fp, encoding="utf-8", errors="ignore") as fh:
            for i, raw in enumerate(fh):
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
                    m = {"file": fp, "line": i + 1, "text": text, "_before": list(before), "_after": []}
                    if context_lines > 0:
                        open_rows.append(m)
                    else:
                        rows.append(_finalize(m, context_lines))
                    if len(rows) + len(open_rows) >= budget:
                        break
                before.append(text)  # no-op when context_lines=0 (maxlen=0 deque)
            for m in open_rows:
                rows.append(_finalize(m, context_lines))
    except OSError:
        return rows[:budget]
    return rows[:budget]


def _finalize(m: dict[str, object], context_lines: int) -> dict[str, object]:
    row: dict[str, object] = {"file": m["file"], "line": m["line"], "text": m["text"]}
    if context_lines > 0:
        row["context"] = "\n".join(
            cast("list[str]", m["_before"]) + [cast(str, m["text"])] + cast("list[str]", m["_after"])
        )
    return row
