from collections.abc import Iterator
import sqlite3

import pytest
from flask import Flask
from flask.testing import FlaskClient
from flask_restx import Api

from api.system import health_ns
from services import embedding_service

pytestmark = pytest.mark.unit


@pytest.fixture(autouse=True)
def _reset_embedding_session() -> Iterator[None]:
    saved = embedding_service._session
    yield
    embedding_service._session = saved


@pytest.fixture
def client(db: sqlite3.Connection) -> Iterator[FlaskClient]:
    app = Flask(__name__)
    api = Api(doc=False)
    api.add_namespace(health_ns)
    api.init_app(app)
    app.config["TESTING"] = True
    with app.test_client() as tc:
        yield tc


class TestReadyEmbeddingsComponent:
    def test_ready_never_reports_embeddings_error_when_onnxruntime_is_really_installed(
        self, client: FlaskClient
    ) -> None:
        import onnxruntime  # noqa: F401 — proves the precondition this test relies on

        resp = client.get("/ready")

        assert resp.get_json()["embeddings"]["status"] != "error"

    def test_ready_reports_loading_not_error_when_session_not_yet_built(
        self, client: FlaskClient
    ) -> None:
        embedding_service._session = None

        resp = client.get("/ready")

        assert resp.status_code == 503
        body = resp.get_json()
        assert body["ready"] is False
        assert body["embeddings"] == {"status": "loading"}
