import sqlite3
from collections.abc import Iterator
from typing import cast

import pytest
from flask.testing import FlaskClient

import services.vault_service as _vault_mod
from services.llm_clients.registry import PROVIDERS_BY_PLATFORM
from services.vault_service import _vault_state

_NAMED_IDS = {"ollama", "anthropic", "gemini", "openai", "deepseek", "minimax", "nvidia"}


def _unwrap_listing(body: "dict[str, object]") -> "list[dict[str, object]]":
    assert body.get("success") is True
    assert "error" not in body
    return cast("list[dict[str, object]]", body["result"])


def _unwrap_error(body: "dict[str, object]") -> str:
    assert body.get("success") is False
    assert body.get("result") == []
    return cast(str, body["error"])


@pytest.mark.unit
class TestProviderCatalog:

    @pytest.fixture(autouse=True)
    def _reset_vault_state(self) -> Iterator[None]:
        _vault_state.dek = None
        _vault_mod._vault_service_instance = None
        yield
        _vault_state.dek = None
        _vault_mod._vault_service_instance = None

    def test_catalog_is_a_curated_preset_list_not_the_full_dump(self, authed_client: tuple[FlaskClient, sqlite3.Connection, object]) -> None:
        client, _db, _store = authed_client

        resp = client.get('/api/providers/catalog')

        assert resp.status_code == 200
        body = cast("dict[str, object]", resp.get_json())
        catalog = _unwrap_listing(body)
        assert "pagination" in body
        assert isinstance(catalog, list), "catalog must be an ordered list of presets"
        assert 10 <= len(catalog) <= 43, f"curated list expected, got {len(catalog)}"

        for preset in catalog:
            assert set(preset) >= {"id", "name", "platform", "host", "needs_key", "needs_host"}
            assert preset['platform'] in PROVIDERS_BY_PLATFORM
            assert isinstance(preset['needs_key'], bool)
            assert isinstance(preset['needs_host'], bool)
            assert isinstance(preset['host'], str)

        ids = {cast(str, p['id']) for p in catalog}
        assert len(ids) == len(catalog), "preset ids must be unique"
        assert _NAMED_IDS <= ids, f"missing named providers: {_NAMED_IDS - ids}"

    def test_named_presets_prefill_the_right_platform_and_host(self, authed_client: tuple[FlaskClient, sqlite3.Connection, object]) -> None:
        client, _db, _store = authed_client

        body = cast("dict[str, object]", client.get('/api/providers/catalog').get_json())
        catalog = _unwrap_listing(body)
        by_id = {cast(str, p['id']): p for p in catalog}

        for entry in catalog:
            assert entry['platform'] == entry['id']

        assert by_id['minimax']['host'] == 'https://api.minimax.io/anthropic'
        assert by_id['minimax']['needs_key'] is True
        assert by_id['minimax']['needs_host'] is True

        assert cast(str, by_id['nvidia']['host']).startswith('https://')
        assert cast(str, by_id['deepseek']['host']).startswith('https://')

        for native in ('anthropic', 'openai', 'gemini'):
            assert by_id[native]['host'] == ''
            assert by_id[native]['needs_host'] is False
            assert by_id[native]['needs_key'] is True

        assert by_id['ollama']['host'] == 'http://localhost:11434'
        for local in ('ollama', 'llama_cpp', 'vllm', 'strata'):
            assert by_id[local]['needs_key'] is False
            assert by_id[local]['needs_host'] is True
            assert cast(str, by_id[local]['host']).startswith('http://')

    def test_unregistered_platform_is_rejected(self, authed_client: tuple[FlaskClient, sqlite3.Connection, object]) -> None:
        client, _db, _store = authed_client

        resp = client.post(
            '/api/providers/list-models', json={'platform': 'not-a-real-platform'},
        )

        assert resp.status_code == 400
        body = cast("dict[str, object]", resp.get_json())
        error = _unwrap_error(body)
        assert "Unsupported platform" in error

