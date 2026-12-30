from __future__ import annotations

import json
import sys
import urllib.request
from pathlib import Path

_API_URL = 'https://models.dev/api.json'
_ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(_ROOT / 'backend'))

_OUTPUT = _ROOT / 'backend' / 'configs' / 'model_efforts.json'


def _models_dev_provider_ids() -> list[str]:
    from services.llm_clients.registry import PROVIDER_CLASSES
    ids: list[str] = []
    for client in PROVIDER_CLASSES:
        provider = client.MODELS_DEV_PROVIDER
        if provider is not None and provider not in ids:
            ids.append(provider)
    return ids


def _effort_values(model: object) -> list[str] | None:
    if not isinstance(model, dict):
        return None
    options = model.get('reasoning_options')
    if not isinstance(options, list):
        return None
    for option in options:
        if not isinstance(option, dict) or option.get('type') != 'effort':
            continue
        values = option.get('values')
        if isinstance(values, list) and all(isinstance(value, str) for value in values):
            return list(values)
    return None


def _provider_efforts(table: object) -> dict[str, list[str]]:
    models = table.get('models') if isinstance(table, dict) else None
    efforts: dict[str, list[str]] = {}
    if not isinstance(models, dict):
        return efforts
    for model_id, model in models.items():
        values = _effort_values(model)
        if values is not None and isinstance(model_id, str):
            efforts[model_id.lower()] = values
    return {key: efforts[key] for key in sorted(efforts)}


def main() -> None:
    providers = _models_dev_provider_ids()
    request = urllib.request.Request(
        _API_URL, headers={'User-Agent': 'chalie/refresh_model_efforts'})
    with urllib.request.urlopen(request, timeout=60) as response:
        api: object = json.load(response)
    if not isinstance(api, dict):
        raise RuntimeError(f'{_API_URL} did not return a provider map')
    snapshot: dict[str, dict[str, list[str]]] = {}
    for provider in providers:
        if provider not in api:
            raise RuntimeError(
                f'{_API_URL} has no provider {provider!r}; '
                'a client declares it as MODELS_DEV_PROVIDER')
        snapshot[provider] = _provider_efforts(api[provider])
    payload = {'source': _API_URL, 'license': 'MIT', 'providers': snapshot}
    _OUTPUT.write_text(json.dumps(payload, indent=1) + '\n', encoding='utf-8')
    print(f'wrote {_OUTPUT}')
    for provider, models in snapshot.items():
        print(f'  {provider}: {len(models)} models')


if __name__ == '__main__':
    main()