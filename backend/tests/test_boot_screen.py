from collections.abc import Iterator
import urllib.error
import urllib.request

import pytest

from boot_screen import BootScreen

pytestmark = pytest.mark.unit


@pytest.fixture
def boot_screen() -> Iterator[tuple[BootScreen, int]]:
    bs = BootScreen("127.0.0.1", 0)
    bs.start()
    assert bs._server is not None, "boot screen failed to bind"
    yield bs, bs._server.server_address[1]
    bs.stop()


def _get(port: int, path: str, accept: str) -> "urllib.error.HTTPError":
    req = urllib.request.Request(
        f"http://127.0.0.1:{port}{path}", headers={"Accept": accept}
    )
    with pytest.raises(urllib.error.HTTPError) as exc_info:
        urllib.request.urlopen(req, timeout=5)
    return exc_info.value


# Bug reported on 2026-07-02: opening Chalie while it was still starting showed a blank page because every connection was reset
def test_browser_navigation_gets_holding_page(boot_screen: tuple[BootScreen, int]) -> None:
    _, port = boot_screen
    resp = _get(port, "/brain/", "text/html,application/xhtml+xml")
    assert resp.code == 503
    assert resp.headers["Content-Type"].startswith("text/html")
    body = resp.read().decode()
    assert "Chalie is starting" in body
    assert "/ready" in body


# Bug reported on 2026-07-02: requests sent while Chalie was still starting were reset instead of being told to wait
def test_fetches_get_starting_json(boot_screen: tuple[BootScreen, int]) -> None:
    _, port = boot_screen
    resp = _get(port, "/auth/status", "*/*")
    assert resp.code == 503
    assert resp.headers["Content-Type"] == "application/json"
    assert b'"ready": false' in resp.read()
