from __future__ import annotations

from contracts.provider_client import ProviderClient
from services.llm_clients.registry import PROVIDER_CLASSES


def _description(client: type[ProviderClient]) -> str:
    regions = client.REGIONS
    if not regions:
        return client.DESCRIPTION
    if len(regions) == 2:
        return 'API key · ' + ' or '.join(label for label, _ in regions)
    return f'API key · {len(regions)} options'


def get_catalog() -> list[dict[str, object]]:
    return [
        {
            "id": client.PLATFORM,
            "name": client.LABEL,
            "platform": client.PLATFORM,
            "group": client.GROUP,
            "description": _description(client),
            "aliases": list(client.ALIASES),
            "host": client.DEFAULT_BASE_URL,
            "needs_key": client.REQUIRES_KEY,
            "needs_host": client.REQUIRES_HOST,
            "regions": [{"label": label, "host": host} for label, host in client.REGIONS],
        }
        for client in PROVIDER_CLASSES
    ]