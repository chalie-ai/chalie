from __future__ import annotations

import json
from collections.abc import Mapping, Sequence
from functools import cache

from configs.enums.thinking_level import ThinkingLevel
from services.file_mapper_service import FileMapperService

_RANK: dict[str, int] = {
    'none': 0,
    'minimal': 1,
    'low': 2,
    'medium': 3,
    'high': 4,
    'xhigh': 5,
    'max': 6,
}


@cache
def _snapshot() -> Mapping[str, Mapping[str, tuple[str, ...]]]:
    path = FileMapperService.get_configs_path('model_efforts.json')
    with path.open(encoding='utf-8') as handle:
        data: object = json.load(handle)
    providers = data.get('providers') if isinstance(data, dict) else None
    if not isinstance(providers, dict):
        raise ValueError(f'{path} has no providers table')
    snapshot: dict[str, Mapping[str, tuple[str, ...]]] = {}
    for provider, models in providers.items():
        if not isinstance(models, dict):
            raise ValueError(f'{path}: provider {provider!r} is not a model table')
        table: dict[str, tuple[str, ...]] = {}
        for model, values in models.items():
            if (
                not isinstance(values, list)
                or not all(isinstance(value, str) for value in values)
            ):
                raise ValueError(
                    f'{path}: {provider!r}/{model!r} has no effort value list')
            table[model] = tuple(values)
        snapshot[provider] = table
    return snapshot


@cache
def _tail_index() -> Mapping[str, Mapping[str, tuple[str, ...]]]:
    snapshot = _snapshot()
    index: dict[str, Mapping[str, tuple[str, ...]]] = {}
    for provider, table in snapshot.items():
        tails: dict[str, tuple[str, ...]] = {}
        for model in sorted(table):
            tail = model.lower().rsplit('/', 1)[-1]
            tails.setdefault(tail, table[model])
        index[provider] = tails
    return index


@cache
def _consensus_index() -> Mapping[str, tuple[str, ...]]:
    tails_by_provider = _tail_index()
    consensus: dict[str, tuple[str, ...]] = {}
    tails: set[str] = set()
    for provider_tails in tails_by_provider.values():
        tails.update(provider_tails)
    for tail in sorted(tails):
        counts: dict[tuple[str, ...], int] = {}
        first: dict[tuple[str, ...], int] = {}
        for position, provider_tails in enumerate(tails_by_provider.values()):
            values = provider_tails.get(tail)
            if values is None:
                continue
            counts[values] = counts.get(values, 0) + 1
            first.setdefault(values, position)
        consensus[tail] = min(
            counts,
            key=lambda values: (-counts[values], first[values]),
        )
    return consensus


def _ranked(values: tuple[str, ...]) -> tuple[str, ...]:
    return tuple(value for value in values if value in _RANK)


def native_efforts(provider: str | None, model: str) -> tuple[str, ...] | None:
    snapshot = _snapshot()
    tails_by_provider = _tail_index()
    key = model.lower()
    tail = key.rsplit('/', 1)[-1]
    if provider is not None:
        own = snapshot.get(provider)
        if own is not None and key in own:
            return _ranked(own[key])
        own_tails = tails_by_provider.get(provider)
        if own_tails is not None:
            values = own_tails.get(tail)
            if values is not None:
                return _ranked(values)
    values = _consensus_index().get(tail)
    if values is not None:
        return _ranked(values)
    return None


def nearest_effort(level: ThinkingLevel, values: Sequence[str]) -> str:
    if level.value in values:
        return level.value
    return max(
        values,
        key=lambda value: (-abs(_RANK[value] - _RANK[level.value]), _RANK[value]),
    )


def effort_for(provider: str | None, model: str, level: ThinkingLevel) -> str | None:
    values = native_efforts(provider, model)
    if not values:
        return None
    return nearest_effort(level, values)