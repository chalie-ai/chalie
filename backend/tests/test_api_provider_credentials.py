import json
import sqlite3
import threading
from collections.abc import Iterator
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import cast

import pytest
from flask.testing import FlaskClient
from werkzeug.test import TestResponse

import services.vault_service as _vault_mod
from contracts.constants.auth import MASTER_USER_ID
from services.vault_service import _vault_state, get_vault_service

_STORED_KEY = "sk-stored-credential-001"


def _unlock_vault(password: str = "test-password") -> None:
    vault = get_vault_service()
    vault.initialize(MASTER_USER_ID, password)
    vault.unlock(MASTER_USER_ID, password)


def _result(resp: TestResponse) -> "dict[str, object]":
    body = cast("dict[str, object]", resp.get_json())
    assert body.get("success") is True, body
    return cast("dict[str, object]", body["result"])


class _ModelsHandler(BaseHTTPRequestHandler):
    """An OpenAI-protocol host that lists models only for one exact bearer."""

    expected_key: str = _STORED_KEY

    def do_GET(self) -> None:  # noqa: N802 — BaseHTTPRequestHandler's contract
        if not self.path.rstrip('/').endswith('/models'):
            self.send_error(404)
            return
        if self.headers.get('Authorization') != f'Bearer {type(self).expected_key}':
            self.send_error(401)
            return
        payload = json.dumps({"data": [{"id": "abacus-2"}, {"id": "abacus-1"}]}).encode()
        self.send_response(200)
        self.send_header('Content-Type', 'application/json')
        self.send_header('Content-Length', str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def do_POST(self) -> None:  # noqa: N802 — BaseHTTPRequestHandler's contract
        self.send_error(400)

    def log_message(self, format: str, *args: object) -> None:
        ...


@pytest.fixture
def models_host() -> Iterator[str]:
    _ModelsHandler.expected_key = _STORED_KEY
    server = ThreadingHTTPServer(('127.0.0.1', 0), _ModelsHandler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield f"http://127.0.0.1:{server.server_address[1]}/v1"
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=5)


@pytest.mark.unit
class TestProviderCredentials:

    @pytest.fixture(autouse=True)
    def _reset_vault_state(self) -> Iterator[None]:
        _vault_state.dek = None
        _vault_mod._vault_service_instance = None
        yield
        _vault_state.dek = None
        _vault_mod._vault_service_instance = None

    def _create(self, host: str = '', key: str = _STORED_KEY) -> int:
        from models.provider import Provider as ProviderModel
        from services.database import Database
        from services.provider_db_service import ProviderDbService

        with Database.transaction():
            provider = ProviderModel(
                name='Editable Provider',
                platform='minimax',
                model='abacus-1',
                host=host,
                api_key=ProviderDbService._seal_api_key(key),
                dimensions=None,
                timeout=120,
                supports_vision=0,
                image_limit=0,
                context_window=None,
            ).save()
        return cast(int, provider.id)

    # Bug reported on 2026-08-18: renaming a provider without re-entering its API key wiped the stored key
    def test_saving_without_the_key_field_keeps_the_stored_credential(
        self, authed_client: tuple[FlaskClient, sqlite3.Connection, object],
    ) -> None:
        client, _db, _store = authed_client
        _unlock_vault()
        provider_id = self._create()

        update = client.post(f'/api/providers/{provider_id}', json={
            'name': 'Renamed Provider',
            'platform': 'minimax',
            'model': 'abacus-1',
        })
        assert update.status_code == 200, update.get_json()
        assert _result(update)['name'] == 'Renamed Provider'

        revealed = client.get(f'/api/providers/api-key/{provider_id}')
        assert revealed.status_code == 200
        assert _result(revealed)['api_key'] == _STORED_KEY

    def test_revealing_an_unknown_or_unaddressed_provider_is_not_found(
        self, authed_client: tuple[FlaskClient, sqlite3.Connection, object],
    ) -> None:
        client, _db, _store = authed_client
        _unlock_vault()

        assert client.get('/api/providers/api-key/999999').status_code == 404
        assert client.get('/api/providers/api-key').status_code == 404

    def test_the_reveal_route_refuses_an_unauthenticated_caller(
        self, db: sqlite3.Connection,
    ) -> None:
        from api import create_app

        app = create_app()
        app.config['TESTING'] = True
        with app.test_client() as anon:
            assert anon.get('/api/providers/api-key/1').status_code == 401
            assert anon.get('/api/providers/all').status_code == 401

    def test_listing_models_without_a_provider_id_is_unchanged(
        self,
        authed_client: tuple[FlaskClient, sqlite3.Connection, object],
        models_host: str,
    ) -> None:
        client, _db, _store = authed_client

        resp = client.post('/api/providers/list-models', json={
            'platform': 'minimax',
            'host': models_host,
            'api_key': _STORED_KEY,
        })

        assert resp.status_code == 200, resp.get_json()
        result = _result(resp)
        assert result['error'] is None
        assert len(cast("list[object]", result['models'])) == 2
