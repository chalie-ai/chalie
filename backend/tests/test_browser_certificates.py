
from __future__ import annotations

import datetime
import ipaddress
import socket
import ssl
import threading
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import cast

import pytest
from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.x509.oid import NameOID
from flask import Flask
from flask.testing import FlaskClient

from tests._browser_live import (
    Site,
    StreamSocket,
    as_frame,
    listed,
    live_server,
    main_socket,
    open_user_tab,
    receive_until,
    signed_in,
)

pytestmark = pytest.mark.e2e

_MARKER = "only a trusted connection ever reads this line"


def _self_signed(where: Path) -> ssl.SSLContext:
    key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "127.0.0.1")])
    now = datetime.datetime.now(datetime.timezone.utc)
    certificate = (
        x509.CertificateBuilder()
        .subject_name(name)
        .issuer_name(name)
        .public_key(key.public_key())
        .serial_number(x509.random_serial_number())
        .not_valid_before(now - datetime.timedelta(days=1))
        .not_valid_after(now + datetime.timedelta(days=1))
        .add_extension(
            x509.SubjectAlternativeName([x509.IPAddress(ipaddress.IPv4Address("127.0.0.1"))]),
            critical=False,
        )
        .sign(key, hashes.SHA256())
    )
    cert_file, key_file = where / "site.crt", where / "site.key"
    cert_file.write_bytes(certificate.public_bytes(serialization.Encoding.PEM))
    key_file.write_bytes(
        key.private_bytes(
            serialization.Encoding.PEM,
            serialization.PrivateFormat.PKCS8,
            serialization.NoEncryption(),
        )
    )
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(cert_file, key_file)
    return context


class _UntrustedSite(ThreadingHTTPServer):

    def __init__(self, context: ssl.SSLContext) -> None:
        super().__init__(("127.0.0.1", 0), _Page)
        self.url = f"https://127.0.0.1:{self.server_address[1]}/"
        self.served: list[str] = []
        self._context = context

    def get_request(self) -> tuple[socket.socket, object]:
        connection, address = self.socket.accept()
        return self._context.wrap_socket(connection, server_side=True, do_handshake_on_connect=False), address

    def handle_error(self, request: object, client_address: object) -> None:
        pass


class _Page(BaseHTTPRequestHandler):
    def do_GET(self) -> None:
        cast(_UntrustedSite, self.server).served.append(self.path)
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.end_headers()
        self.wfile.write(f"<title>Untrusted</title><p>{_MARKER}</p>".encode())

    def log_message(self, format: str, *args: object) -> None:  # noqa: A002 — the base class's name
        pass


@contextmanager
def _serving_untrusted(keys: Path) -> Iterator[_UntrustedSite]:
    keys.mkdir()
    site = _UntrustedSite(_self_signed(keys))
    thread = threading.Thread(target=site.serve_forever, name="untrusted-site", daemon=True)
    thread.start()
    try:
        yield site
    finally:
        site.shutdown()
        site.server_close()
        thread.join(timeout=5)


@pytest.fixture
def untrusted_site(tmp_path: Path) -> Iterator[_UntrustedSite]:
    with _serving_untrusted(tmp_path / "keys") as site:
        yield site


def _heard(ui: StreamSocket, want: Callable[[], bool]) -> None:
    receive_until(ui, lambda m: as_frame(m, "browser_tabs_changed") is not None and want())


def _refusal(client: FlaskClient, tab_id: str) -> object:
    [row] = [t for t in listed(client) if t["id"] == tab_id]
    return row["certificate_error"]


def _warning(site: _UntrustedSite, host: str = "127.0.0.1") -> dict[str, object]:
    port = site.server_address[1]
    url = site.url if host == "127.0.0.1" else f"https://{host}:{port}/"
    return {"host": host, "port": port, "error": "ERR_CERT_AUTHORITY_INVALID", "url": url}


def test_going_back_from_the_warning_shows_the_page_the_tab_stayed_on_and_allows_nothing(
    app: Flask, site: Site, untrusted_site: _UntrustedSite,
) -> None:
    client, token = signed_in(app)
    with live_server(app) as host, main_socket(host, token) as ui:
        tab = open_user_tab(client, f"{site.url}/a", "Page A")
        assert client.post(f"/api/browser/navigate/{tab.id}", json={"url": untrusted_site.url}).status_code == 204
        _heard(ui, lambda: _refusal(client, tab.id) == _warning(untrusted_site))

        assert client.post(f"/api/browser/history/{tab.id}", json={"action": "back"}).status_code == 204
        [row] = listed(client)
        assert (row["certificate_error"], row["url"], row["title"]) == (None, f"{site.url}/a", "Page A")

        assert client.post(f"/api/browser/navigate/{tab.id}", json={"url": untrusted_site.url}).status_code == 204
        _heard(ui, lambda: _refusal(client, tab.id) == _warning(untrusted_site))
    assert untrusted_site.served == []


