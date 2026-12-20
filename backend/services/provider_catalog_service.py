from __future__ import annotations

from services.llm_clients.registry import PROVIDER_CLASSES


def get_catalog() -> list[dict[str, object]]:
    return [
        {
            "id": client.PLATFORM,
            "name": client.LABEL,
            "platform": client.PLATFORM,
            "host": client.DEFAULT_BASE_URL,
            "needs_key": client.REQUIRES_KEY,
            "needs_host": client.REQUIRES_HOST,
            "regions": [{"label": label, "host": host} for label, host in client.REGIONS],
        }
        for client in PROVIDER_CLASSES
    ]
