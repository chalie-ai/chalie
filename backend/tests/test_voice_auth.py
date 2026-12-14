import io
import sqlite3

import pytest
from flask.testing import FlaskClient

from services.wrapper_auth_service import WrapperAuthService

pytestmark = pytest.mark.unit


def _make_client() -> FlaskClient:
    from api import create_app
    app = create_app()
    app.config['TESTING'] = True
    return app.test_client()


class TestVoiceEndpointsRejectUnauthenticated:
    # Bug reported on 2026-06-20: /voice/* routes had no auth on a 0.0.0.0-bound server, so any LAN host could use STT/TTS and /voice/health leaked model paths
    def test_health_requires_auth(self, db: sqlite3.Connection) -> None:
        resp = _make_client().get('/api/voice/health')
        assert resp.status_code == 401
        assert resp.get_json() == {"error": "invalid_token"}

    # Bug reported on 2026-06-20: /voice/transcribe was reachable without auth, letting any LAN host burn STT compute
    def test_transcribe_requires_auth(self, db: sqlite3.Connection) -> None:
        resp = _make_client().post(
            '/api/voice/transcribe',
            data={"file": (io.BytesIO(b"RIFF....WAVE"), "clip.wav")},
            content_type="multipart/form-data",
        )
        assert resp.status_code == 401
        assert resp.get_json() == {"error": "invalid_token"}


class TestVoiceEndpointsAllowAuthenticated:
    # Bug reported on 2026-06-20: /voice/* routes had no auth on a 0.0.0.0-bound server, so any LAN host could use STT/TTS and /voice/health leaked model paths
    def test_health_with_bearer_reaches_handler(self, db: sqlite3.Connection) -> None:
        raw_token, _wrapper_id = WrapperAuthService().create_token(
            name="voice-auth-test",
        )
        resp = _make_client().get(
            '/api/voice/health', headers={"Authorization": f"Bearer {raw_token}"},
        )
        assert resp.status_code == 200
        assert resp.get_json()["result"]["status"] in ("ok", "loading", "unavailable")