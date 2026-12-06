from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class VecLane:
    """One vector sidecar: the table holding the packed embeddings and the
    base-table column whose text the embedding is generated from."""

    table: str
    source: str


@dataclass(frozen=True)
class SearchConfig:
    """The declared search-index footprint of a searchable model: the base table
    its sidecars index, plus the columns each posting is built from."""

    base_table: str
    fts_table: str
    fts_columns: tuple[str, ...]
    vec_lanes: tuple[VecLane, ...]
    text_columns: tuple[str, ...]
    kind_column: str | None = None
    indexed_column: str = "indexed_at"
    heal_where: str = "deleted_at IS NULL"


DATA_GRAPH_SEARCH = SearchConfig(
    base_table="data_graph",
    fts_table="data_graph_fts",
    fts_columns=("key", "value", "kind"),
    vec_lanes=(
        VecLane("data_graph_key_vec", "key"),
        VecLane("data_graph_value_vec", "value"),
    ),
    text_columns=("key", "value"),
    kind_column="kind",
    heal_where="deleted_at IS NULL AND active = 1",
)


_REGISTRY: dict[str, SearchConfig | None] = {}


def register_kind(kind: str, config: SearchConfig | None) -> None:
    _REGISTRY[kind] = config


def is_searchable(kind: str) -> bool:
    return _REGISTRY.get(kind) is not None


_TABLE_REGISTRY: dict[str, SearchConfig] = {}


def register_table(config: SearchConfig) -> None:
    _TABLE_REGISTRY[config.base_table] = config


def config_for_table(table: str) -> SearchConfig | None:
    return _TABLE_REGISTRY.get(table)


def searchable_tables() -> tuple[str, ...]:
    return tuple(_TABLE_REGISTRY)


register_table(DATA_GRAPH_SEARCH)
