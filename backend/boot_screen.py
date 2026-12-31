import base64
import html
import json
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

_STATUS_BODY = json.dumps({"ready": False, "status": "starting"}).encode()

_FAILURE: str | None = None


def _font_face_css() -> str:
    assets = (
        Path(__file__).resolve().parents[1]
        / "frontend" / "apps" / "interface" / "dist" / "assets"
    )
    rules = []
    for family, pattern, weight in (
        (
            "Epilogue Variable",
            "epilogue-latin-wght-normal-*.woff2",
            "100 900",
        ),
        (
            "Inter Variable",
            "inter-latin-wght-normal-*.woff2",
            "100 900",
        ),
        (
            "JetBrains Mono Variable",
            "jetbrains-mono-latin-wght-normal-*.woff2",
            "100 800",
        ),
    ):
        matches = sorted(assets.glob(pattern))
        if not matches:
            continue
        data = base64.b64encode(matches[0].read_bytes()).decode("ascii")
        rules.append(
            "@font-face{font-family:'%s';font-style:normal;font-display:swap;"
            "font-weight:%s;src:url('data:font/woff2;base64,%s')"
            " format('woff2-variations')}" % (family, weight, data)
        )
    return "\n".join(rules)


_FONTS = _font_face_css()
_FONTS_BYTES = _FONTS.encode("ascii")

_PAGE = (
    b"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Chalie &mdash; starting</title>
<style>
  """
    + _FONTS_BYTES
    + b"""
  :root{--bg:#0E0B10;--text:#F5F0F7;--muted:#A79FAF;--pink:#FF4FA3}
  @media (prefers-color-scheme:light){
    :root{--bg:#FAFAFB;--text:#0E0B10;--muted:#5C5862;--pink:#C20A6C}
  }
  html,body{height:100%;margin:0}
  body{display:flex;align-items:center;justify-content:center;
    background:var(--bg);color:var(--text);
    font:15px/1.55 'Inter Variable',system-ui,-apple-system,sans-serif}
  main{text-align:center;padding:2rem}
  .dot{width:16px;height:16px;margin:0 auto 1.5rem;
    background:var(--pink);animation:working 1.4s ease-in-out infinite}
  @keyframes working{50%{opacity:.3}}
  @media (prefers-reduced-motion:reduce){.dot{animation:none}}
  h1{font-family:'Epilogue Variable',system-ui,sans-serif;
    font-size:1.25rem;margin:0 0 .5rem;font-weight:800;letter-spacing:-.02em}
  p{margin:0 auto;color:var(--muted);max-width:34ch}
</style>
</head>
<body>
<main>
  <div class="dot" role="status" aria-label="Loading"></div>
  <h1>Chalie is starting</h1>
  <p>Setting things up &mdash; the first start can take a few minutes.
     This page refreshes automatically.</p>
</main>
<script>
(async function poll(){
  try{
    const r = await fetch("/ready",{cache:"no-store"});
    if(r.ok){location.reload();return}
  }catch{}
  setTimeout(poll,2000);
})();
</script>
</body>
</html>
"""
)


_FAIL_PAGE = (
    """<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Chalie &mdash; failed to start</title>
<style>
  """
    + _FONTS
    + """
  :root{--bg:#0E0B10;--surface:#1B1620;--text:#F5F0F7;--muted:#A79FAF;--deny-text:#FF6B5E}
  @media (prefers-color-scheme:light){
    :root{--bg:#FAFAFB;--surface:#FFFFFF;--text:#0E0B10;--muted:#5C5862;--deny-text:#B83226}
  }
  html,body{height:100%%;margin:0}
  body{display:flex;align-items:center;justify-content:center;
    background:var(--bg);color:var(--text);
    font:15px/1.55 'Inter Variable',system-ui,-apple-system,sans-serif}
  main{text-align:center;padding:2rem;max-width:52ch}
  h1{font-family:'Epilogue Variable',system-ui,sans-serif;
    font-size:1.25rem;margin:0 0 .75rem;font-weight:800;letter-spacing:-.02em}
  code{display:block;margin:0 0 .75rem;padding:8px 16px;
    background:var(--surface);color:var(--deny-text);
    font:12px/1.5 'JetBrains Mono Variable',ui-monospace,SFMono-Regular,Menlo,monospace;
    word-break:break-word;text-align:left}
  p{margin:0;color:var(--muted)}
</style>
</head>
<body>
<main>
  <h1>Chalie failed to load</h1>
  <code>%s</code>
  <p>Chalie stopped before starting rather than running degraded.
     Install the missing dependency and start Chalie again.</p>
</main>
</body>
</html>
"""
)


class _Handler(BaseHTTPRequestHandler):
    """Answers every request with 503 until the real server takes the port."""

    def _answer(self, with_body: bool = True) -> None:
        wants_html = "text/html" in (self.headers.get("Accept") or "")
        if _FAILURE is not None:
            body = (
                _FAIL_PAGE % html.escape(_FAILURE)
            ).encode() if wants_html else json.dumps(
                {"ready": False, "status": "failed", "error": _FAILURE},
            ).encode()
        else:
            body = _PAGE if wants_html else _STATUS_BODY
        self.send_response(503)
        self.send_header(
            "Content-Type",
            "text/html; charset=utf-8" if wants_html else "application/json",
        )
        self.send_header("Content-Length", str(len(body)))
        if _FAILURE is None:
            self.send_header("Retry-After", "2")
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        if with_body:
            self.wfile.write(body)

    def do_GET(self) -> None:
        """Invoked by BaseHTTPRequestHandler for GET requests."""
        self._answer()

    def do_POST(self) -> None:
        """Invoked by BaseHTTPRequestHandler for POST requests."""
        self._answer()

    def do_HEAD(self) -> None:
        """Invoked by BaseHTTPRequestHandler for HEAD requests."""
        self._answer(with_body=False)

    def log_message(self, format: str, *args: object) -> None:
        """Invoked by BaseHTTPRequestHandler after each response."""


class BootScreen:
    """Owns ``host:port`` from process start until the real server takes over."""

    def __init__(self, host: str, port: int) -> None:
        self._host = host
        self._port = port
        self._server: ThreadingHTTPServer | None = None

    def start(self) -> None:
        try:
            self._server = ThreadingHTTPServer((self._host, self._port), _Handler)
        except OSError as exc:
            print(f"[BOOT] holding page skipped: {exc}", file=sys.stderr, flush=True)
            return
        threading.Thread(
            target=self._server.serve_forever, name="boot-screen", daemon=True
        ).start()

    def fail(self, detail: str) -> None:
        global _FAILURE  # noqa: PLW0603
        _FAILURE = detail

    def serve_forever(self) -> None:
        if self._server is None:
            return
        try:
            threading.Event().wait()
        except KeyboardInterrupt:
            pass

    def stop(self) -> None:
        if self._server is None:
            return
        self._server.shutdown()
        self._server.server_close()
        self._server = None
