from __future__ import annotations

from pathlib import Path

import pytest

from services.file_index_service import FileIndexService
from services.file_mapper_service import FileMapperService

pytestmark = pytest.mark.unit


@pytest.fixture
def store(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    docs = tmp_path / "documents"
    docs.mkdir()
    monkeypatch.setattr(FileMapperService, "_DOCUMENTS_DIR", docs)
    monkeypatch.setattr(
        FileMapperService, "get_file_index_db_path", lambda *_: tmp_path / "file_index.sqlite"
    )
    return docs


def test_pushed_text_is_found(store: Path) -> None:
    p = store / "note.txt"
    p.write_text("harbourwalrus minutes")

    FileIndexService().upsert_content(str(p), "harbourwalrus minutes")

    assert FileIndexService().search("harbourwalrus") == [str(p)]


def test_repush_replaces_old_text(store: Path) -> None:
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
    outside = tmp_path / "outside.txt"
    outside.write_text("strayheron")

    FileIndexService().upsert_content(str(outside), "strayheron")

    assert FileIndexService().search("strayheron") == []


def test_pushed_file_deleted_from_disk_is_not_returned(store: Path) -> None:
    p = store / "gone.txt"
    p.write_text("vanishedotter")
    service = FileIndexService()
    service.upsert_content(str(p), "vanishedotter")

    p.unlink()

    assert service.search("vanishedotter") == []


def test_outside_store_rows_never_crowd_out_a_store_hit(
    tmp_path: Path, store: Path,
) -> None:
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
