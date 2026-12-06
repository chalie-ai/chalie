"""Feature tests for the push-only file index: real SQLite FTS5, real files
in a temporary documents store, zero mocks.

The index has no watcher, no crawl, and no reconcile step — rows enter
exclusively through ``upsert_content``, the file parser's sole write path.
These tests drive that push path and the store-only, exists-on-disk
``search()`` against the real FTS5 table, with the documents store and the
index db redirected into ``tmp_path`` the same blessed way
``test_chat_attachment_filepath_pipeline.py`` does (both patches land
BEFORE any ingest runs, so the real data/ dirs are never touched).
"""

from __future__ import annotations

from pathlib import Path

import pytest

from services.file_index_service import FileIndexService
from services.file_mapper_service import FileMapperService
from services.file_parser_service import FileParserService

pytestmark = pytest.mark.unit


# ── Inline minimal-PDF builder (no new dependency; pdfplumber is already a
# hard dependency of services/text_extractor.py and is what index_file's
# extraction path uses) ────────────────────────────────────────────────────

def _minimal_pdf_bytes(text: str) -> bytes:
    """Hand-build the smallest single-page PDF pdfplumber can extract text from:
    a Catalog, one Page with a Helvetica font resource, and a content stream
    that draws *text* with a single Tj operator. No compression, no images —
    just enough structure (objects, xref table, trailer) to be a valid PDF."""
    content = f"BT /F1 24 Tf 10 50 Td ({text}) Tj ET".encode("latin-1")
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 4 0 R >> >> "
        b"/MediaBox [0 0 200 100] /Contents 5 0 R >>",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        b"<< /Length " + str(len(content)).encode("ascii") + b" >>\nstream\n"
        + content + b"\nendstream",
    ]

    out = bytearray(b"%PDF-1.4\n")
    offsets: list[int] = []
    for i, body in enumerate(objects, start=1):
        offsets.append(len(out))
        out += f"{i} 0 obj\n".encode("ascii")
        out += body
        out += b"\nendobj\n"

    xref_offset = len(out)
    count = len(objects) + 1
    out += f"xref\n0 {count}\n".encode("ascii")
    out += b"0000000000 65535 f \n"
    for off in offsets:
        out += f"{off:010d} 00000 n \n".encode("ascii")
    out += b"trailer\n"
    out += f"<< /Size {count} /Root 1 0 R >>\n".encode("ascii")
    out += b"startxref\n"
    out += f"{xref_offset}\n".encode("ascii")
    out += b"%%EOF"
    return bytes(out)


# ── Fixtures ────────────────────────────────────────────────────────────────

@pytest.fixture
def store(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    """The blessed hermetic redirect: the documents store and the index db
    path both land under ``tmp_path`` before any ingest runs, so the real
    data/ dirs are never touched. Returns the temporary documents store."""
    docs = tmp_path / "documents"
    docs.mkdir()
    monkeypatch.setattr(FileMapperService, "_DOCUMENTS_DIR", docs)
    monkeypatch.setattr(
        FileMapperService, "get_file_index_db_path", lambda *_: tmp_path / "file_index.sqlite"
    )
    return docs


# ── Tests ─────────────────────────────────────────────────────────────────

def test_pushed_text_is_found(store: Path) -> None:
    """Text pushed via upsert_content is immediately found by search."""
    p = store / "note.txt"
    p.write_text("harbourwalrus minutes")

    FileIndexService().upsert_content(str(p), "harbourwalrus minutes")

    assert FileIndexService().search("harbourwalrus") == [str(p)]


def test_repush_replaces_old_text(store: Path) -> None:
    """A second upsert for the same path replaces the first row: the old
    token stops matching, the new one matches."""
    p = store / "note.txt"
    p.write_text("oldtokenquill")
    service = FileIndexService()
    service.upsert_content(str(p), "oldtokenquill")

    p.write_text("newtokenquill")
    service.upsert_content(str(p), "newtokenquill")

    assert service.search("oldtokenquill") == []
    assert service.search("newtokenquill") == [str(p)]


def test_row_outside_the_documents_store_is_never_returned(
    tmp_path: Path, store: Path,
) -> None:
    """A row written for a real file OUTSIDE the documents store is filtered
    out of search by the store prefix, no matter how it got in."""
    outside = tmp_path / "outside.txt"
    outside.write_text("strayheron")

    FileIndexService().upsert_content(str(outside), "strayheron")

    assert FileIndexService().search("strayheron") == []


def test_pushed_file_deleted_from_disk_is_not_returned(store: Path) -> None:
    """A row whose file no longer exists on disk is dropped from search
    results, so stale rows never surface."""
    p = store / "gone.txt"
    p.write_text("vanishedotter")
    service = FileIndexService()
    service.upsert_content(str(p), "vanishedotter")

    p.unlink()

    assert service.search("vanishedotter") == []


def test_outside_store_rows_never_crowd_out_a_store_hit(
    tmp_path: Path, store: Path,
) -> None:
    """The store prefix filter runs in SQL BEFORE the limit, so 15 matching
    rows outside the store cannot push the single in-store hit past
    limit=3."""
    crawl = tmp_path / "crawl"
    crawl.mkdir()
    service = FileIndexService()
    for i in range(15):
        p = crawl / f"crawl{i:02d}.txt"
        p.write_text("crowdtoken")
        service.upsert_content(str(p), "crowdtoken")

    docs_file = store / "crowd.txt"
    docs_file.write_text("crowdtoken")
    service.upsert_content(str(docs_file), "crowdtoken")

    assert service.search("crowdtoken", limit=3) == [str(docs_file)]


def test_ingested_pdf_is_found_by_its_body_text(tmp_path: Path, store: Path) -> None:
    """A PDF ingested through FileParserService's real extract->copy->index
    path is searchable by its extracted body text, and the stored path lands
    inside the documents store."""
    src = tmp_path / "src" / "invoice.pdf"
    src.parent.mkdir(parents=True)
    src.write_bytes(_minimal_pdf_bytes("ChaliePdfProbeXyzzy"))

    saved, _ = FileParserService().ingest(str(src))

    assert saved.startswith(str(store))
    assert FileIndexService().search("ChaliePdfProbeXyzzy") == [saved]
