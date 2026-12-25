import http.server
import threading

import pytest

from services import web_fetch


@pytest.mark.unit
def test_fetch_page_reaches_a_host_on_the_local_network() -> None:
    # Bug reported on 2026-08-03: Chalie could not open the user's own site on a private address
    class _Handler(http.server.BaseHTTPRequestHandler):
        def do_GET(self) -> None:  # noqa: N802
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(b"<h1>internal site</h1>")

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), _Handler)
    port = int(server.server_address[1])
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        body, _ = web_fetch.fetch_page(f"http://127.0.0.1:{port}/")
    finally:
        server.shutdown()
        server.server_close()

    assert "<h1>internal site</h1>" in body
