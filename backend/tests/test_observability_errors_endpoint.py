import json
import sqlite3
from collections.abc import Iterator
from pathlib import Path

import pytest
from flask.testing import FlaskClient

import api.system as system_module
from api.system import health_ns, system_ns
from tests.restx_test_app import mount_namespace


@pytest.fixture
def client(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    db: sqlite3.Connection,
) -> Iterator[tuple[FlaskClient, Path]]:

    log_file = tmp_path / "chalie.log"

    monkeypatch.setattr(system_module, "_LOG_FILE_PATH", str(log_file))

    monkeypatch.setattr(
        "api.auth._validate_user_token",
        lambda *_args, **_kwargs: True,
    )

    app = mount_namespace(health_ns, system_ns)
    app.config["TESTING"] = True

    with app.test_client() as tc:
        yield tc, log_file


def _log_line(level: str, message: str, timestamp: str = "2026-05-03T10:00:00.000000Z") -> str:
    return json.dumps({
        "timestamp": timestamp,
        "level": level,
        "logger": "services.something",
        "service": "services",
        "message": message,
    })


@pytest.mark.unit
class TestObservabilityErrorsEndpoint:

    # Bug reported on 2026-05-03: the errors endpoint crashed on logs over 256 KB because the tail seek was end-relative on a text-mode file
    def test_large_file_triggers_tail_seek(self, client: tuple[FlaskClient, Path]) -> None:
        tc, log_file = client
        from api.system import _LOG_TAIL_BYTES

        pad_line = _log_line("INFO", "x" * 100, "2026-05-03T08:00:00.000000Z")
        n_pad = (_LOG_TAIL_BYTES // len(pad_line)) + 200
        lines = [pad_line] * n_pad
        lines.append(_log_line("ERROR", "tail-error", "2026-05-03T09:00:00.000000Z"))

        log_file.write_text("\n".join(lines) + "\n", encoding="utf-8")
        assert log_file.stat().st_size > _LOG_TAIL_BYTES

        resp = tc.get("/api/system/observability/errors")

        assert resp.status_code == 200
        data = resp.get_json()
        messages = [e["message"] for e in data["errors"]]
        assert "tail-error" in messages