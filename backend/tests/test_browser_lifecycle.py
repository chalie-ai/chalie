
from __future__ import annotations

from pathlib import Path

import pytest
from flask import Flask

from tests._browser_live import (
    Site,
    launches,
    open_user_tab,
    signed_in,
    wait_for,
)
from tools.browser import pool
from tools.browser.tabs import Tab

pytestmark = pytest.mark.e2e


def _titled(tab: Tab, title: str) -> bool:
    return wait_for(tab, lambda: tab.title == title)


def test_a_site_the_user_signed_in_to_stays_signed_in_after_the_browser_relaunches(
    app: Flask, site: Site, browser_data: Path
) -> None:
    client, _token = signed_in(app)
    before = open_user_tab(client, f"{site.url}/whoami", "No cookie")
    moved = client.post(
        f"/api/browser/navigate/{before.id}", json={"url": f"{site.url}/login"}
    )
    assert moved.status_code == 204, moved.data
    assert _titled(before, "Signed in"), before.title
    back = client.post(
        f"/api/browser/navigate/{before.id}", json={"url": f"{site.url}/whoami"}
    )
    assert back.status_code == 204, back.data
    assert _titled(before, "sid=signed-in"), before.title

    assert client.delete(f"/api/browser/tabs/{before.id}").status_code == 204
    pool.get_pool().execute(pool._close)
    browsers = launches()

    open_user_tab(client, f"{site.url}/whoami", "sid=signed-in")
    assert launches() == browsers + 1
    assert any(browser_data.iterdir())
