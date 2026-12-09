from __future__ import annotations

import logging
import os as _os
import shutil as _shutil

from services.file_index_service import FileIndexService
from services.file_mapper_service import FileMapperService

logger = logging.getLogger(__name__)


class FileParserService:
    """Place a file in the documents store, and index the text it extracts."""

    def _extract(self, path: str) -> str:
        try:
            from services.text_reader import TextReader

            text = TextReader(path).get_value()
        except Exception as exc:
            raise ValueError(f"Extraction failed for {path!r}: {exc}") from exc

        if not text or not text.strip():
            raise ValueError(f"No content could be extracted from {path!r}.")
        return text

    def place(
        self,
        src_path: str,
        *,
        name: str | None = None,
        subdir: str | None = None,
    ) -> str:
        if not src_path or not _os.path.isfile(src_path):
            raise ValueError(f"No file at path: {src_path}")

        from services.filename_utils import safe_filename

        stored_name = safe_filename(name or _os.path.basename(src_path)) or "unnamed_file"
        if subdir is not None and subdir != safe_filename(subdir):
            raise ValueError(f"Invalid subdir: {subdir!r}")

        return self._copy_to_store(src_path, stored_name, subdir)

    def index(self, saved_path: str) -> str:
        text = self._extract(saved_path)
        FileIndexService().upsert_content(saved_path, text)
        return text

    def _copy_to_store(
        self, src_path: str, stored_name: str, subdir: str | None
    ) -> str:
        base_dir = FileMapperService.get_documents_path(subdir) if subdir else FileMapperService.get_documents_path()
        _os.makedirs(base_dir, exist_ok=True)

        stem, ext = _os.path.splitext(stored_name)
        candidate = _os.path.join(base_dir, stored_name)
        counter = 1
        while _os.path.exists(candidate):
            candidate = _os.path.join(base_dir, f"{stem}_{counter}{ext}")
            counter += 1

        _shutil.copyfile(src_path, candidate)
        return candidate
