from __future__ import annotations

import sqlite3

import pytest
from flask.testing import FlaskClient

pytestmark = pytest.mark.unit


@pytest.fixture
def client(db: sqlite3.Connection) -> FlaskClient:
    from api import create_app
    app = create_app()
    app.config["TESTING"] = True
    return app.test_client()


class TestUnknownApiPathsFailLoud:
    # Bug reported on 2026-07-10: unknown /api/* paths were answered with the SPA index as HTML 200, masking missing or renamed routes as success
    def test_unknown_api_path_returns_json_404_envelope(self, client: FlaskClient) -> None:
        resp = client.get("/api/definitely-not-a-route")
        assert resp.status_code == 404
        assert resp.content_type.startswith("application/json")
        assert resp.get_json() == {"success": False, "result": [], "error": "Not found"}

    # Bug reported on 2026-07-10: unknown /api/* paths were answered with the SPA index as HTML 200, masking missing or renamed routes as success
    def test_bare_api_segment_returns_json_404_envelope(self, client: FlaskClient) -> None:
        resp = client.get("/api")
        assert resp.status_code == 404
        assert resp.get_json() == {"success": False, "result": [], "error": "Not found"}

    # Bug reported on 2026-07-10: unknown /api/* paths were answered with the SPA index as HTML 200, masking missing or renamed routes as success
    def test_registered_api_route_is_untouched_by_the_guard(self, client: FlaskClient) -> None:
        resp = client.get("/api/providers/all")
        assert resp.status_code == 401
        assert resp.get_json() == {"error": "invalid_token"}

    # Bug reported on 2026-07-10: unknown /api/* paths were answered with the SPA index as HTML 200, masking missing or renamed routes as success
    def test_unknown_non_api_path_still_serves_the_spa_index(self, client: FlaskClient) -> None:
        resp = client.get("/some-client-side-route")
        assert resp.status_code == 200
        assert resp.content_type.startswith("text/html")