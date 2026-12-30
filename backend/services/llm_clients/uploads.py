from __future__ import annotations

import logging
import threading

logger = logging.getLogger(__name__)


class CallUploads:
    """The files uploaded for one provider call; deletes the provider's copies once the call ends."""

    def __init__(self, config: dict[str, object]) -> None:
        self._config = config
        self._file_ids: list[str] = []

    def add(self, file_id: str) -> None:
        self._file_ids.append(file_id)

    def __enter__(self) -> CallUploads:
        return self

    def __exit__(self, *exc_info: object) -> None:
        file_ids = self._file_ids
        self._file_ids = []
        if not file_ids:
            return
        threading.Thread(
            target=_delete_copies, args=(self._config, file_ids), daemon=True,
        ).start()


def _delete_one(config: dict[str, object], file_id: str) -> None:
    from services.provider_service import ProviderService

    ProviderService.run(config, lambda client: client.delete_upload(file_id))


def _delete_copies(config: dict[str, object], file_ids: list[str]) -> None:
    for file_id in file_ids:
        try:
            _delete_one(config, file_id)
        except Exception as exc:
            logger.warning(
                "[%s] uploaded file delete failed for %s: %s",
                config.get("platform"), file_id, exc,
            )
