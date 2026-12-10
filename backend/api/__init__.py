import importlib
import logging
import mimetypes
import pkgutil
from collections.abc import Callable
from pathlib import Path
from typing import cast

from flask import Flask, Blueprint, Response, g, redirect, send_file, send_from_directory
from flask.typing import ResponseReturnValue
from flask_compress import Compress
from flask_cors import CORS
from flask_restx import Api, Namespace

from models.setting import Setting
from services.file_mapper_service import FileMapperService
from .auth import require_auth
from .response.response import Response as ApiResponse

logger = logging.getLogger(__name__)


mimetypes.add_type('application/javascript', '.js')
mimetypes.add_type('application/javascript', '.mjs')
mimetypes.add_type('application/json', '.json')
mimetypes.add_type('text/css', '.css')
mimetypes.add_type('text/html', '.html')


def _register_namespaces(app: Flask, api: Api) -> None:
    package = importlib.import_module(__name__)
    seen: set[int] = set()
    for module_info in pkgutil.iter_modules(package.__path__):
        if module_info.name.startswith('_'):
            continue
        module = importlib.import_module(f"{__name__}.{module_info.name}")
        for attr_name, attr in vars(module).items():
            if isinstance(attr, Namespace) and id(attr) not in seen:
                api.add_namespace(attr)
                seen.add(id(attr))
                logger.info("[REST API] Registered %s.%s", module_info.name, attr_name)
        for attr_name, attr in vars(module).items():
            if isinstance(attr, Blueprint) and not isinstance(attr, Namespace) and id(attr) not in seen:
                app.register_blueprint(attr)
                seen.add(id(attr))
                logger.info("[REST API] Registered blueprint %s.%s", module_info.name, attr_name)

    from .routes import ROUTES
    for controller in ROUTES:
        api.add_namespace(controller.namespace())
        logger.info("[REST API] Registered /api/%s → %s", controller.slug, type(controller).__name__)


_SECURITY_HEADERS = {
    "X-Content-Type-Options": "nosniff",
    "X-Frame-Options": "SAMEORIGIN",
    "Referrer-Policy": "strict-origin-when-cross-origin",
}


def deployment_domain() -> str | None:
    try:
        domain = (Setting.get_value(Setting.DEPLOYMENT_DOMAIN) or "").strip()
    except Exception as exc:
        logger.warning("[REST API] deployment_domain unreadable: %s", exc)
        return None
    return domain or None


def _deployment_origins() -> list[str]:
    domain = deployment_domain()
    return [f"https://{domain}", f"http://{domain}"] if domain else []


def _configure_app(app: Flask) -> None:
    app.config['MAX_CONTENT_LENGTH'] = 50 * 1024 * 1024
    app.config['RESTX_INCLUDE_ALL_MODELS'] = True

    from werkzeug.middleware.proxy_fix import ProxyFix
    setattr(app, 'wsgi_app', ProxyFix(app.wsgi_app, x_for=1, x_proto=1, x_host=1, x_prefix=1))

    CORS(app, origins=_deployment_origins(), supports_credentials=True)

    app.config['COMPRESS_MIMETYPES'] = ['application/json']
    Compress(app)

    @app.after_request
    def _apply_security_headers(response: Response) -> Response:
        for header, value in _SECURITY_HEADERS.items():
            response.headers.setdefault(header, value)
        if response.mimetype == "application/json":
            response.headers.setdefault("Cache-Control", "no-store")
        return response


def _register_preflight_login(app: Flask) -> None:
    @app.before_request
    def _preflight_login() -> None:
        from flask import request
        from services.auth_service import AuthService
        from services.auth_session_service import validate_session
        g.preflight_login = False
        if validate_session(request):
            return
        if AuthService().try_login():
            g.preflight_login = not validate_session(request)

    @app.after_request
    def _attach_preflight_session(response: Response) -> Response:
        if getattr(g, "preflight_login", False):
            from services.auth_session_service import create_session
            create_session(response)
        return response


def _register_static_routes(app: Flask) -> None:
    interface_dir = FileMapperService.get_frontend_path("apps", "interface", "dist")
    brain_dir = FileMapperService.get_frontend_path("apps", "brain", "dist")

    _IMMUTABLE_CACHE = 'public, max-age=31536000, immutable'
    _NO_CACHE = 'no-cache, no-store, must-revalidate'
    _NO_STORE = 'no-store'
    _ARTIFACT_CSP = 'sandbox allow-scripts'

    def _send_index(directory: Path, filename: str = 'index.html') -> Response:
        resp = send_from_directory(str(directory), filename)
        resp.headers['Cache-Control'] = _NO_CACHE
        return resp

    def _artifact_response(response: Response) -> Response:
        response.headers['Content-Security-Policy'] = _ARTIFACT_CSP
        response.headers['Cache-Control'] = _NO_STORE
        return response

    def _send_asset(directory: Path, filename: str) -> Response:
        resp = send_from_directory(str(directory), filename)
        resp.headers['Cache-Control'] = _IMMUTABLE_CACHE
        return resp

    @app.route('/brain', methods=["GET"])
    def brain_index_no_slash() -> ResponseReturnValue:
        return redirect('/brain/', code=301)

    @app.route('/brain/', methods=["GET"])
    def brain_index() -> ResponseReturnValue:
        from services.auth_session_service import validate_session
        from flask import request
        if not validate_session(request):
            return redirect('/login/?next=/brain/')
        return _send_index(brain_dir)

    @app.route('/brain/<path:filename>', methods=["GET"])
    def brain_static(filename: str) -> ResponseReturnValue:
        from services.auth_session_service import validate_session
        from flask import request
        if not validate_session(request):
            return redirect(f'/login/?next=/brain/{filename}')
        candidate = brain_dir / filename
        if candidate.is_file():
            if filename.startswith('assets/'):
                return _send_asset(brain_dir, filename)
            return send_from_directory(str(brain_dir), filename)
        return _send_index(brain_dir)

    @app.route('/login', methods=["GET"])
    def login_index_no_slash() -> ResponseReturnValue:
        return redirect('/login/', code=301)

    @app.route('/login/', methods=["GET"])
    def login_index() -> ResponseReturnValue:
        return _send_index(interface_dir, 'login/index.html')

    @app.route('/on-boarding', methods=["GET"])
    def onboarding_index_no_slash() -> ResponseReturnValue:
        return redirect('/on-boarding/', code=301)

    @app.route('/on-boarding/', methods=["GET"])
    def onboarding_index() -> ResponseReturnValue:
        return _send_index(interface_dir, 'on-boarding/index.html')

    @app.route('/artifacts/<name>', methods=["GET"])
    def artifact_page(name: str) -> ResponseReturnValue:
        """Invoked by Flask for GET /artifacts/<name>"""
        from flask import request
        from services.artifact_service import ArtifactService, PRIVATE
        from services.auth_session_service import validate_session

        artifact = ArtifactService.find(name)
        if artifact is None:
            return _artifact_response(Response("Not found", status=404))
        if artifact.visibility == PRIVATE and not validate_session(request):
            return _artifact_response(Response("Forbidden", status=403))
        return _artifact_response(send_file(artifact.path, mimetype="text/html"))

    @app.route('/<path:filename>', methods=["GET"])
    def interface_static(filename: str) -> ResponseReturnValue:
        if filename == 'api' or filename.startswith('api/'):
            return ApiResponse.failure("Not found"), 404
        candidate = interface_dir / filename
        if candidate.is_file():
            if filename.startswith('assets/'):
                return _send_asset(interface_dir, filename)
            return send_from_directory(str(interface_dir), filename)
        return _send_index(interface_dir)

    @app.route('/', methods=["GET"])
    def interface_index() -> ResponseReturnValue:
        return _send_index(interface_dir)


def create_app() -> Flask:
    app = Flask(__name__)

    api = Api(
        title="Chalie API",
        version="1.0",
        description="REST API for Chalie",
        doc="/swagger/",
    )

    _configure_app(app)
    _register_preflight_login(app)
    _register_namespaces(app, api)

    from flask_sock import Sock
    sock = Sock(app)
    from .websocket import register_websocket
    register_websocket(sock)

    _register_static_routes(app)

    api.init_app(app)

    for endpoint in ("specs", "doc"):
        view = cast("Callable[..., ResponseReturnValue]", app.view_functions[endpoint])
        app.view_functions[endpoint] = require_auth(view)

    logger.info("[REST API] All namespaces + WebSocket + static serving registered")
    return app
