import secrets
import sqlite3
from typing import cast

import pytest
from flask.testing import FlaskClient

import services.vault_service as _vault_mod
from contracts.constants.auth import MASTER_USER_ID
from services.vault_service import _vault_state, get_vault_service


def _unlock_vault(password: str = "test-password") -> None:
    vault = get_vault_service()
    vault.initialize(MASTER_USER_ID, password)
    vault.unlock(MASTER_USER_ID, password)


def _unwrap_error(body: "dict[str, object]") -> str:
    assert body.get("success") is False
    assert body.get("result") == []
    return cast(str, body["error"])


@pytest.mark.unit
class TestOpenAICompatibleProvider:

    @pytest.fixture(autouse=True)
    def _reset_vault_state(self) -> object:
        _vault_state.dek = None
        _vault_mod._vault_service_instance = None
        yield
        _vault_state.dek = None
        _vault_mod._vault_service_instance = None

    def test_build_client_returns_openai_compatible_client(self) -> None:
        from services.llm_clients.factory import build_client
        from services.llm_clients.openai import OpenAIClient
        from services.llm_clients.openai_compatible import OpenAICompatibleClient

        config: dict[str, object] = {
            'platform': 'openai_compatible',
            'model': 'MiniMax-M2',
            'host': 'https://api.minimax.io/v1',
            'api_key': secrets.token_hex(16),
        }

        client = build_client(config)

        assert isinstance(client, OpenAICompatibleClient)
        assert not isinstance(client, OpenAIClient)

    def test_get_client_uses_host_as_base_url(self) -> None:
        from services.llm_clients.openai_compatible import OpenAICompatibleClient

        config: dict[str, object] = {
            'platform': 'openai_compatible',
            'model': 'MiniMax-M2',
            'host': 'https://api.minimax.io/v1',
            'api_key': secrets.token_hex(16),
        }

        client = OpenAICompatibleClient(config)
        openai_client = client._get_client()

        from urllib.parse import urlparse
        parsed = urlparse(str(openai_client.base_url))
        assert parsed.hostname == 'api.minimax.io'
        assert parsed.path.startswith('/v1')

    def test_standard_openai_platform_uses_default_base_url(self) -> None:
        from services.llm_clients.openai import OpenAIClient

        config: dict[str, object] = {
            'platform': 'openai',
            'model': 'gpt-4o-mini',
            'api_key': secrets.token_hex(16),
        }

        client = OpenAIClient(config)
        openai_client = client._get_client()

        from urllib.parse import urlparse
        assert urlparse(str(openai_client.base_url)).hostname == 'api.openai.com'

    def test_post_openai_compatible_without_host_returns_error(self, authed_client: tuple[FlaskClient, sqlite3.Connection, object]) -> None:
        client, _, _store = authed_client
        _unlock_vault()

        resp = client.post('/api/providers/-1', json={
            'name': 'minimax-no-host',
            'platform': 'openai_compatible',
            'model': 'MiniMax-M2',
            'api_key': secrets.token_hex(16),
        })

        assert resp.status_code == 400, (
            f"Expected 400 for missing host, got {resp.status_code}: "
            f"{resp.get_data(as_text=True)}"
        )
        body = cast("dict[str, object]", resp.get_json())
        error_text = _unwrap_error(body).lower()
        assert 'host' in error_text or 'required' in error_text or 'error' in error_text
