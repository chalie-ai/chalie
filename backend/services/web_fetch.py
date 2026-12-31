from __future__ import annotations

import os
from itertools import islice

import requests

from exceptions import DownloadTooLarge

DEFAULT_CHUNK_SIZE = 8192

DEFAULT_TIMEOUT = 15

BROWSER: dict[str, str] = {
    "User-Agent": (
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) "
        "AppleWebKit/537.36 (KHTML, like Gecko) "
        "Chrome/131.0.0.0 Safari/537.36"
    ),
    "Accept": (
        "text/html,application/xhtml+xml,application/xml;q=0.9,"
        "image/avif,image/webp,image/apng,*/*;q=0.8,"
        "application/signed-exchange;v=b3;q=0.7"
    ),
    "Accept-Language": "en-US,en;q=0.9",
    "Accept-Encoding": "gzip, deflate, br",
    "Cache-Control": "max-age=0",
    "Sec-Ch-Ua": '"Google Chrome";v="131", "Chromium";v="131", "Not_A Brand";v="24"',
    "Sec-Ch-Ua-Mobile": "?0",
    "Sec-Ch-Ua-Platform": '"macOS"',
    "Sec-Fetch-Dest": "document",
    "Sec-Fetch-Mode": "navigate",
    "Sec-Fetch-Site": "none",
    "Sec-Fetch-User": "?1",
    "Upgrade-Insecure-Requests": "1",
}

DOWNLOAD: dict[str, str] = {
    "User-Agent": "Mozilla/5.0 (compatible; ChalieBot/1.0; +https://chalie.ai)",
}


def fetch_page(
    url: str,
    *,
    profile: dict[str, str] = BROWSER,
    timeout: float = DEFAULT_TIMEOUT,
    verify: bool = False,
    allow_redirects: bool = True,
) -> tuple[str, str]:
    with requests.Session() as session:
        session.headers.update(profile)
        response = session.get(
            url, timeout=timeout, allow_redirects=allow_redirects, verify=verify
        )
        response.raise_for_status()
        content_type = response.headers.get("Content-Type", "").split(";")[0].strip().lower()
        return response.text, content_type


def fetch_first_bytes(url: str, size: int) -> bytes:
    with requests.get(
        url, stream=True, timeout=DEFAULT_TIMEOUT, headers=DOWNLOAD
    ) as response:
        response.raise_for_status()
        return b"".join(islice(response.iter_content(chunk_size=1), size))


def stream_to_file(
    url: str,
    dest_path: str,
    *,
    profile: dict[str, str] = DOWNLOAD,
    timeout: float = DEFAULT_TIMEOUT,
    chunk_size: int = DEFAULT_CHUNK_SIZE,
    max_bytes: int | None = None,
) -> tuple[int, str]:
    os.makedirs(os.path.dirname(dest_path), exist_ok=True)

    response = requests.get(
        url, stream=True, timeout=timeout, headers=profile
    )
    with response:
        response.raise_for_status()

        if max_bytes is not None:
            declared = response.headers.get("Content-Length")
            if declared is not None and declared.isdigit() and int(declared) > max_bytes:
                raise DownloadTooLarge(max_bytes)

        content_type = (
            response.headers.get("Content-Type", "").split(";")[0].strip().lower()
        )

        written = 0
        try:
            with open(dest_path, "wb") as fh:
                for chunk in response.iter_content(chunk_size=chunk_size):
                    if not chunk:
                        continue
                    written += len(chunk)
                    if max_bytes is not None and written > max_bytes:
                        raise DownloadTooLarge(max_bytes)
                    fh.write(chunk)
        except (DownloadTooLarge, OSError):
            if os.path.exists(dest_path):
                os.remove(dest_path)
            raise

        return written, content_type
