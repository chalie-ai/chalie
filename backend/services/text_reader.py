from __future__ import annotations

import os
from typing import ClassVar
from urllib.parse import urlparse

from exceptions import (
    NoReadableContent,
    NoTextContent,
    NotAFile,
    SourceIsVisual,
    SystemPathBlocked,
)
from services.web_fetch import BROWSER, fetch_page


class TextReader:
    _URL_FETCH_TIMEOUT: ClassVar[int] = 15

    _BLOCKED_PATH_PREFIXES: ClassVar[tuple[str, ...]] = ("/etc", "/proc", "/dev", "/sys", "/var/run")

    _PLAINTEXT_EXTENSIONS: ClassVar[tuple[str, ...]] = (
        ".diff", ".patch", ".txt", ".md", ".rst", ".csv", ".tsv", ".log",
        ".json", ".yaml", ".yml", ".toml", ".ini", ".py", ".js", ".ts", ".sh",
    )

    def __init__(self, file_path_or_url: str) -> None:
        self._source: str = file_path_or_url.strip()

    def get_value(self) -> str:
        if TextReader.is_url(self._source):
            return self._read_url()
        return self._read_file()


    @staticmethod
    def is_url(source: str) -> bool:
        return urlparse(source).scheme in ("http", "https", "ftp")

    @classmethod
    def _is_plaintext_path(cls, path: str) -> bool:
        return path.lower().endswith(cls._PLAINTEXT_EXTENSIONS)


    def _read_url(self) -> str:
        html, content_type = fetch_page(
            self._source, profile=BROWSER, timeout=self._URL_FETCH_TIMEOUT
        )

        from services.text_extractor import extract_html

        path = urlparse(self._source).path
        is_plaintext = (
            (content_type.startswith("text/") and content_type != "text/html")
            or self._is_plaintext_path(path)
        )

        content = html if is_plaintext else extract_html(html, url=self._source)

        if not content or not content.strip():
            raise NoReadableContent("The page was fetched but no readable text could be extracted.")

        return content


    def _read_file(self) -> str:
        expanded = os.path.expanduser(self._source)
        resolved = os.path.realpath(expanded)

        if self._is_blocked_path(expanded) or self._is_blocked_path(resolved):
            raise SystemPathBlocked("Reading this system path is not permitted.")

        if not os.path.exists(resolved):
            raise FileNotFoundError("No file exists at that path.")

        if not os.path.isfile(resolved):
            raise NotAFile("That path is not a file.")

        if not os.access(resolved, os.R_OK):
            raise PermissionError("That file exists but cannot be read (no permission).")

        from abilities.read import ReadAbility  # noqa: PLC0415
        from services.file_kind import FileKind  # noqa: PLC0415
        from services.text_extractor import extract_text  # noqa: PLC0415

        kind = FileKind.of(resolved)

        if kind.kind == "image":
            raise SourceIsVisual(f"That file is an image, not a text file — {ReadAbility.NAME} cannot see images.")

        if kind.kind == "pdf":
            raise SourceIsVisual(
                f"That file is a PDF — {ReadAbility.NAME} cannot read PDFs; "
                "the vision tool sees them as one tall image."
            )

        if kind.kind == "video":
            raise SourceIsVisual(f"That file is a video, not a text file — {ReadAbility.NAME} cannot see videos.")

        content = extract_text(resolved)

        if not content or not content.strip():
            raise NoTextContent("No text content could be extracted from that file.")

        return content


    @classmethod
    def _is_blocked_path(cls, path: str) -> bool:
        return any(
            path == p or path.startswith(p + "/")
            for p in cls._BLOCKED_PATH_PREFIXES
        )
