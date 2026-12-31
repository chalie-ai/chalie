from collections.abc import Iterator
import urllib.error
import urllib.request

import pytest

from boot_screen import BootScreen

pytestmark = pytest.mark.unit


@pytest.fixture
def boot_port() -> Iterator[int]:
    bs = BootScreen("127.0.0.1", 0)
    bs.start()
    assert bs._server is not None, "boot screen failed to bind"
    yield bs._server.server_address[1]
    bs.stop()


# Bug reported on 2026-07-02: opening Chalie while it was still starting showed a blank page because every connection was reset
def test_browser_navigation_gets_holding_page(boot_port: int) -> None:
    req = urllib.request.Request(
        f"http://127.0.0.1:{boot_port}/brain/",
        headers={"Accept": "text/html,application/xhtml+xml"},
    )
    with pytest.raises(urllib.error.HTTPError) as exc_info:
        urllib.request.urlopen(req, timeout=5)
    resp = exc_info.value
    assert resp.code == 503
    assert resp.headers["Content-Type"].startswith("text/html")
    body = resp.read().decode()
    assert "Chalie is starting" in body
    assert "/ready" in body
