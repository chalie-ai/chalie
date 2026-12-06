import os
from pathlib import Path
from typing import cast

import pytest

from abilities import search_files
from abilities._result import ToolResult
from abilities.search_files import SearchFilesAbility
from contracts.params.search_files_params_bag import (
    SearchFilesGlobParams,
    SearchFilesGrepParams,
    SearchFilesParamsBag,
)
from services.file_index_service import FileIndexService
from services.file_mapper_service import FileMapperService

pytestmark = pytest.mark.unit


def _run(action: str, query: str, directory: str | None = None, **extra: object) -> ToolResult:
    params: dict[str, object] = {"action": action, "query": query, **extra}
    if directory is not None:
        params["directory"] = directory
    # Build the bag exactly as the dispatch seam does — from_params returns the
    # error ToolResult directly, so the error-path tests still see the envelope.
    bag = SearchFilesParamsBag.from_params(params)
    if isinstance(bag, ToolResult):
        return bag
    return SearchFilesAbility().run(bag)


def _glob_files(tr: ToolResult) -> list[str]:
    """The list of matched paths from a glob success body."""
    assert tr.status == "success"
    assert isinstance(tr.body, dict)
    return cast(list[str], tr.body["files"])


def _grep_rows(tr: ToolResult) -> list[dict[str, object]]:
    """The match rows from a grep success body (always under ``matches``)."""
    assert tr.status == "success"
    assert isinstance(tr.body, dict)
    return cast(list[dict[str, object]], tr.body["matches"])


# ── validation ────────────────────────────────────────────────────


def test_page_below_one_clamps_to_first_page(tmp_path: Path) -> None:
    (tmp_path / "a.py").write_text("x")
    tr = _run("glob", "*.py", str(tmp_path), page=0)
    assert tr.status == "success"
    assert tr.meta["page"] == 1
    assert len(_glob_files(tr)) == 1


def test_context_lines_over_max_clamps_to_max(tmp_path: Path) -> None:
    # 61 lines with the match in the middle: the clamped width of 20 renders
    # 20 above + the match + 20 below = 41 context lines (an unclamped 21
    # would render 43).
    content = "\n".join(f"line {i}" for i in range(1, 62))
    (tmp_path / "a.py").write_text(content)
    tr = _run("grep", "line 31", str(tmp_path), context_lines=21)
    rows = _grep_rows(tr)
    assert len(rows) == 1
    assert len(cast(str, rows[0]["context"]).split("\n")) == 41


def test_directory_not_found_returns_error() -> None:
    tr = _run("glob", "*.py", "/nonexistent_dir_xyz_12345")
    assert tr.status == "error"
    assert tr.code == "directory-not-found"
    assert "not found" in str(tr.body).lower()


def test_a_file_path_as_directory_is_searched_as_that_one_file(tmp_path: Path) -> None:
    """``directory`` may name a FILE — grep reads its lines, glob matches its
    name — exactly like ``grep -r PATTERN some/file`` / ``find some/file -name``.
    """
    f = tmp_path / "notes.txt"
    f.write_text("NEEDLE here\nother line\n")

    grepped = _grep_rows(_run("grep", "NEEDLE", str(f), context_lines=0))
    assert [r["text"] for r in grepped] == ["NEEDLE here"]
    assert cast(str, grepped[0]["file"]) == os.path.realpath(str(f))

    globbed = _glob_files(_run("glob", "*.txt", str(f)))
    assert globbed == [os.path.realpath(str(f))]

    # a name that does not match is an empty success, never an error
    miss = _run("glob", "*.py", str(f))
    assert miss.status == "success"
    assert miss.body == "No files found."


def test_bag_directory_defaults_to_home() -> None:
    glob_bag = SearchFilesParamsBag.from_params({"action": "glob", "query": "x"})
    assert isinstance(glob_bag, SearchFilesGlobParams)
    assert glob_bag.directory == "~"

    grep_bag = SearchFilesParamsBag.from_params({"action": "grep", "query": "x"})
    assert isinstance(grep_bag, SearchFilesGrepParams)
    assert grep_bag.directory == "~"


@pytest.mark.parametrize("action", ["glob", "grep"])
def test_blank_or_missing_query_returns_empty_query_error(action: str) -> None:
    blank = _run(action, "   ")
    assert blank.status == "error"
    assert blank.code == "empty-query"

    missing = SearchFilesParamsBag.from_params({"action": action})
    assert isinstance(missing, ToolResult)
    assert missing.status == "error"
    assert missing.code == "empty-query"


# ── glob ──────────────────────────────────────────────────────────


def test_glob_returns_absolute_paths(tmp_path: Path) -> None:
    (tmp_path / "alpha.py").write_text("# a")
    (tmp_path / "beta.txt").write_text("# b")
    (tmp_path / "gamma.py").write_text("# c")

    tr = _run("glob", "*.py", str(tmp_path))
    paths = _glob_files(tr)
    names = sorted(os.path.basename(p) for p in paths)
    assert names == ["alpha.py", "gamma.py"]
    for p in paths:
        assert os.path.isabs(p)
    assert tr.meta["count"] == 2


def test_glob_recursive(tmp_path: Path) -> None:
    sub = tmp_path / "deep" / "nested"
    sub.mkdir(parents=True)
    (sub / "found.log").write_text("x")
    (tmp_path / "top.log").write_text("x")

    tr = _run("glob", "**/*.log", str(tmp_path))
    names = sorted(os.path.basename(p) for p in _glob_files(tr))
    assert names == ["found.log", "top.log"]


def test_glob_no_match_is_a_plain_no_files_found(tmp_path: Path) -> None:
    """Zero hits is what ``find`` prints, not a fault: a plain success whose body
    says "No files found." — never a ``code=no-results`` error."""
    tr = _run("glob", "*.nonexistent", str(tmp_path))
    assert tr.status == "success"
    assert tr.code is None
    assert tr.body == "No files found."
    assert tr.meta["count"] == 0


# ── pagination (50 files / 25 matched lines per page) ─────────────


def test_glob_paginates_50_per_page(tmp_path: Path) -> None:
    for i in range(120):
        (tmp_path / f"f{i:03d}.dat").write_text("x")

    p1 = _run("glob", "*.dat", str(tmp_path))  # page defaults to 1
    assert len(_glob_files(p1)) == 50
    assert p1.meta["page"] == 1
    assert p1.meta["page_count"] == 3
    assert p1.meta["count"] == 120
    assert "You are currently on page 1 from 3 pages" in str(p1.body)

    p2 = _run("glob", "*.dat", str(tmp_path), page=2)
    p3 = _run("glob", "*.dat", str(tmp_path), page=3)
    assert len(_glob_files(p2)) == 50
    assert len(_glob_files(p3)) == 20
    # every file appears exactly once across the three pages
    seen = set(_glob_files(p1)) | set(_glob_files(p2)) | set(_glob_files(p3))
    assert len(seen) == 120

    # an out-of-range page clamps to the last page rather than erroring/emptying
    clamp = _run("glob", "*.dat", str(tmp_path), page=99)
    assert clamp.meta["page"] == 3
    assert len(_glob_files(clamp)) == 20


def test_single_page_carries_no_pagination_note(tmp_path: Path) -> None:
    (tmp_path / "a.dat").write_text("x")
    tr = _run("glob", "*.dat", str(tmp_path))
    assert tr.meta["page_count"] == 1
    assert "currently on page" not in str(tr.body)


def test_grep_paginates_25_per_page(tmp_path: Path) -> None:
    # a single file with 60 matching lines = 60 results = 3 pages (NOT 1
    # result): grep paginates one result per matched line, not per file.
    (tmp_path / "log.txt").write_text("".join(f"hit {i}\n" for i in range(60)))

    p1 = _run("grep", "hit", str(tmp_path), context_lines=0)
    assert len(_grep_rows(p1)) == 25
    assert p1.meta["count"] == 60
    assert p1.meta["page_count"] == 3
    assert "You are currently on page 1 from 3 pages" in str(p1.body)

    p2 = _run("grep", "hit", str(tmp_path), page=2, context_lines=0)
    assert len(_grep_rows(p2)) == 25

    p3 = _run("grep", "hit", str(tmp_path), page=3, context_lines=0)
    rows3 = _grep_rows(p3)
    assert [r["line"] for r in rows3] == list(range(51, 61))  # trailing 10 of 60 matched lines


# ── special-file safety (the hang fix) ────────────────────────────


def test_skip_prunes_special_filesystem_prefixes() -> None:
    assert search_files._skip("/proc")
    assert search_files._skip("/proc/123/maps")
    assert search_files._skip("/sys/kernel")
    assert search_files._skip("/dev/null")
    assert not search_files._skip("/home/user/proc_notes")  # substring, not a prefix
    assert not search_files._skip("/etc/hosts")


def test_grep_skips_non_regular_files_without_hanging(tmp_path: Path) -> None:
    (tmp_path / "real.txt").write_text("hello world\n")
    os.mkfifo(tmp_path / "pipe")  # a FIFO: open()-for-read blocks forever with no writer

    tr = _run("grep", "hello", str(tmp_path), context_lines=0)  # must NOT park on the fifo
    rows = _grep_rows(tr)
    assert [r["text"] for r in rows] == ["hello world"]  # real file found, pipe skipped


def test_grep_skips_a_binary_file_that_holds_the_pattern(tmp_path: Path) -> None:
    """``grep -I``: a NUL byte in the first 8 KiB marks a file binary, and its
    content is never searched line by line — so a multi-GB image with no
    newlines can never arrive in memory as one enormous line."""
    blob = tmp_path / "disk.img"
    blob.write_bytes(b"NEEDLE\x00" + b"\xff" * 4096)
    assert b"NEEDLE" in blob.read_bytes()  # the pattern IS in the bytes
    (tmp_path / "notes.txt").write_text("NEEDLE in plain text\n")

    tr = _run("grep", "NEEDLE", str(tmp_path), context_lines=0)
    rows = _grep_rows(tr)
    assert [os.path.basename(cast(str, r["file"])) for r in rows] == ["notes.txt"]
    assert tr.meta["count"] == 1


# ── grep content / context ────────────────────────────────────────


def test_grep_returns_rows_with_context(tmp_path: Path) -> None:
    content = "\n".join(f"line {i}" for i in range(1, 12))
    (tmp_path / "a.py").write_text(content)

    tr = _run("grep", "line 6", str(tmp_path), context_lines=2)
    rows = _grep_rows(tr)
    assert len(rows) == 1
    row = rows[0]
    assert cast(str, row["file"]).endswith("a.py")
    assert os.path.isabs(cast(str, row["file"]))
    assert row["line"] == 6
    assert row["text"] == "line 6"
    assert "line 4" in cast(str, row["context"])
    assert "line 6" in cast(str, row["context"])
    assert "line 8" in cast(str, row["context"])


def test_grep_rows_span_multiple_files(tmp_path: Path) -> None:
    (tmp_path / "a.py").write_text("NEEDLE\n")
    (tmp_path / "b.py").write_text("NEEDLE\n")

    tr = _run("grep", "NEEDLE", str(tmp_path))
    rows = _grep_rows(tr)
    files = {os.path.basename(cast(str, r["file"])) for r in rows}
    assert files == {"a.py", "b.py"}
    assert tr.meta["count"] == 2


def test_grep_no_match_is_a_plain_no_matches_found(tmp_path: Path) -> None:
    """Zero matched lines is what ``grep`` prints, not a fault."""
    (tmp_path / "a.py").write_text("nothing here\n")
    tr = _run("grep", "NONEXISTENT", str(tmp_path))
    assert tr.status == "success"
    assert tr.code is None
    assert tr.body == "No matches found."
    assert tr.meta["count"] == 0


def test_grep_context_lines_default_and_override(tmp_path: Path) -> None:
    content = "\n".join(f"line {i}" for i in range(1, 20))
    (tmp_path / "f.py").write_text(content)

    default_tr = _run("grep", "line 10", str(tmp_path))
    default_row = _grep_rows(default_tr)[0]
    assert "line 5" in cast(str, default_row["context"])
    assert "line 10" in cast(str, default_row["context"])
    assert "line 15" in cast(str, default_row["context"])

    override_tr = _run("grep", "line 10", str(tmp_path), context_lines=1)
    override_row = _grep_rows(override_tr)[0]
    ctx_lines = cast(str, override_row["context"]).split("\n")
    assert ctx_lines == ["line 9", "line 10", "line 11"]


def test_grep_emits_one_row_per_match(tmp_path: Path) -> None:
    (tmp_path / "f.py").write_text("a\nMATCH1\nc\nMATCH2\ne\nf\n")
    tr = _run("grep", "MATCH", str(tmp_path), context_lines=1)
    rows = _grep_rows(tr)
    assert [r["line"] for r in rows] == [2, 4]
    assert [r["text"] for r in rows] == ["MATCH1", "MATCH2"]


def test_grep_supports_regex(tmp_path: Path) -> None:
    (tmp_path / "f.py").write_text("foo123bar\nhello\nfoo456bar\n")
    tr = _run("grep", r"foo\d+bar", str(tmp_path), context_lines=0)
    rows = _grep_rows(tr)
    texts = sorted(cast(str, r["text"]) for r in rows)
    assert texts == ["foo123bar", "foo456bar"]
    # context_lines=0 → no context field on the rows.
    assert all("context" not in r for r in rows)


def test_grep_invalid_regex_is_matched_as_literal_text(tmp_path: Path) -> None:
    """``sqlite3.connect(`` is not a Python regex, but a plain grep would still
    find that text — so it is escaped and matched literally, never refused."""
    (tmp_path / "db.py").write_text("def open_db(path):\n    sqlite3.connect(path)\n")

    tr = _run("grep", "sqlite3.connect(", str(tmp_path), context_lines=0)
    rows = _grep_rows(tr)
    assert [r["text"] for r in rows] == ["    sqlite3.connect(path)"]
    assert rows[0]["line"] == 2
    assert isinstance(tr.body, dict)
    assert "literal" in str(tr.body["note"])


# ── grep: stored documents (file index) ───────────────────────────
#
# A grep page 1 may carry ``body["documents"]``: stored files (attachments,
# screenshots, PDFs) whose saved text contains every word of the query,
# surfaced by FileIndexService. Each test redirects the documents store
# (FileMapperService._DOCUMENTS_DIR -> tmp_path/"docs") and the index db path
# (get_file_index_db_path -> tmp_path/"file_index.sqlite") — the blessed pair
# every docs-dir test uses — so every row the test pushes lands INSIDE the
# documents store the push-only search() filters to, and this test's own setup
# FileIndexService() and the one the ability constructs internally both land
# on the SAME real sqlite file. No mocks: real files under tmp_path, saved
# text pushed with upsert_content().


def test_grep_lists_a_stored_image_by_its_saved_description(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    docs = tmp_path / "docs"
    docs.mkdir()
    monkeypatch.setattr(FileMapperService, "_DOCUMENTS_DIR", docs)
    monkeypatch.setattr(
        FileMapperService, "get_file_index_db_path", lambda *_: tmp_path / "file_index.sqlite"
    )
    photo = docs / "photo.png"
    photo.write_bytes(b"\x89PNG\r\n\x1a\nimage bytes that do not contain the query words")
    FileIndexService().upsert_content(str(photo), "a red bicycle leaning on a wall")

    tr = _run("grep", "red bicycle", str(docs))
    assert tr.status == "success"
    assert _grep_rows(tr) == []  # the PNG bytes do not contain the query → zero live matches
    assert tr.meta["count"] == 0
    assert isinstance(tr.body, dict)
    assert tr.body["documents"] == [os.path.realpath(str(photo))]


def test_grep_never_repeats_a_live_match_in_documents(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    docs = tmp_path / "docs"
    docs.mkdir()
    monkeypatch.setattr(FileMapperService, "_DOCUMENTS_DIR", docs)
    monkeypatch.setattr(
        FileMapperService, "get_file_index_db_path", lambda *_: tmp_path / "file_index.sqlite"
    )
    notes = docs / "notes.txt"
    notes.write_text("red bicycle\n")
    FileIndexService().upsert_content(str(notes), notes.read_text())

    tr = _run("grep", "red bicycle", str(docs))
    rows = _grep_rows(tr)
    real = os.path.realpath(str(notes))
    assert {os.path.realpath(cast(str, r["file"])) for r in rows} == {real}
    assert isinstance(tr.body, dict)
    assert "documents" not in tr.body  # a file the live walk already surfaced is never repeated


def test_grep_documents_outside_the_search_root_are_left_out(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    docs = tmp_path / "docs"
    docs.mkdir()
    elsewhere = tmp_path / "elsewhere"
    elsewhere.mkdir()
    monkeypatch.setattr(FileMapperService, "_DOCUMENTS_DIR", docs)
    monkeypatch.setattr(
        FileMapperService, "get_file_index_db_path", lambda *_: tmp_path / "file_index.sqlite"
    )
    stored = docs / "note.txt"
    stored.write_text("red bicycle\n")
    FileIndexService().upsert_content(str(stored), stored.read_text())

    tr = _run("grep", "red bicycle", str(elsewhere))
    assert tr.status == "success"
    assert tr.body == "No matches found."  # empty under this root, live and stored
    assert tr.meta["count"] == 0


def test_grep_query_with_fts_operators_still_finds_a_stored_document(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    docs = tmp_path / "docs"
    docs.mkdir()
    monkeypatch.setattr(FileMapperService, "_DOCUMENTS_DIR", docs)
    monkeypatch.setattr(
        FileMapperService, "get_file_index_db_path", lambda *_: tmp_path / "file_index.sqlite"
    )
    scan = docs / "scan.png"
    scan.write_bytes(b"\x89PNG\r\n\x1a\nimage bytes that do not contain the query words")
    FileIndexService().upsert_content(str(scan), "invoice stamped NOT approved by finance")

    # a leading NOT is an FTS5 syntax error unless the user's words are taken as plain text
    tr = _run("grep", "NOT approved", str(docs))
    assert tr.status == "success"
    assert _grep_rows(tr) == []  # the PNG bytes do not contain the query → found only via the index
    assert isinstance(tr.body, dict)
    assert tr.body["documents"] == [os.path.realpath(str(scan))]


def test_grep_lists_documents_on_the_first_page_only(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    docs = tmp_path / "docs"
    docs.mkdir()
    monkeypatch.setattr(FileMapperService, "_DOCUMENTS_DIR", docs)
    monkeypatch.setattr(
        FileMapperService, "get_file_index_db_path", lambda *_: tmp_path / "file_index.sqlite"
    )
    (docs / "notes.txt").write_text("".join(f"kitchen line {i}\n" for i in range(30)))
    photo = docs / "photo.png"
    photo.write_bytes(b"\x89PNG\r\n\x1a\nimage bytes that do not contain the query words")
    FileIndexService().upsert_content(str(photo), "a kitchen with a red table")

    first = _run("grep", "kitchen", str(docs))
    assert isinstance(first.body, dict)
    assert first.body["documents"] == [os.path.realpath(str(photo))]

    second = _run("grep", "kitchen", str(docs), page=2)
    assert second.status == "success"
    assert len(_grep_rows(second)) == 5
    assert isinstance(second.body, dict)
    assert "documents" not in second.body
