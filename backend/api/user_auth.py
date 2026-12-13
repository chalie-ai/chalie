import base64
import hashlib
import hmac
import json
import logging
import secrets
from typing import cast

from flask import request, jsonify
from flask.typing import ResponseReturnValue
from flask_restx import Namespace, Resource
from werkzeug.security import generate_password_hash

from services.auth_service import AuthService
from .auth import require_auth
from contracts.constants.auth import LOGIN_RATE_LIMIT, LOGIN_RATE_WINDOW_SECONDS
from .dto import Error, expects, responds, register_dto
from .dto.auth import (
    AuthStatus,
    DeviceTokenRequest,
    DeviceTokenResponse,
    LoginRequest,
    RegisterRequest,
    VaultResult,
)


logger = logging.getLogger(__name__)

user_auth_ns = Namespace('user_auth', description='Master account authentication', path='/api/auth')

register_dto(
    user_auth_ns,
    AuthStatus,
    RegisterRequest,
    LoginRequest,
    DeviceTokenRequest,
    DeviceTokenResponse,
    VaultResult,
    Error,
)

_m = user_auth_ns.models

_DEVICE_REDIRECT_URI = "chalie://auth"


@user_auth_ns.route('/status')
class AuthStatusResource(Resource):
    @user_auth_ns.doc(description="Check whether master account exists, providers are configured, and the caller has a session; returns vault_state.")
    @user_auth_ns.response(200, "Auth status", _m["AuthStatus"])
    @user_auth_ns.response(500, "Failed to check auth status", _m["Error"])
    @responds(AuthStatus)
    def get(self) -> AuthStatus | ResponseReturnValue:
        try:
            from services.database import Database
            from services.auth_session_service import validate_session

            conn = Database.conn()
            account_count = cast("tuple[int, ...]", conn.execute(
                "SELECT COUNT(*) FROM master_account"
            ).fetchone())[0]
            provider_count = cast("tuple[int, ...]", conn.execute(
                "SELECT COUNT(*) FROM providers"
            ).fetchone())[0]

            has_session = validate_session(request)
            vault_state = AuthService().vault_state()

            try:
                from services.provider_db_service import ProviderDbService
                has_vision = (
                    ProviderDbService().get_vision_provider()
                    is not None
                )
            except Exception:
                has_vision = False

            return AuthStatus(
                has_master_account=account_count > 0,
                has_providers=provider_count > 0,
                has_session=has_session,
                vault_state=vault_state,
                has_vision_provider=has_vision,
            )
        except Exception as e:
            logger.error(f"[REST API] Auth status error: {e}")
            return {"error": "Failed to check auth status"}, 500


@user_auth_ns.route('/register')
class RegisterResource(Resource):
    @user_auth_ns.doc(description="Create master account. Fails (409) if one exists. Sets session cookie on success; the vault is initialised and immediately unlocked.")
    @user_auth_ns.expect(_m["RegisterRequest"])
    @user_auth_ns.response(201, "Account created", _m["VaultResult"])
    @user_auth_ns.response(409, "Master account already exists", _m["Error"])
    @user_auth_ns.response(422, "Validation failed", _m["Error"])
    @user_auth_ns.response(500, "Failed to create account", _m["Error"])
    @expects(RegisterRequest)
    def post(self, dto: RegisterRequest) -> ResponseReturnValue:
        try:
            from services.database import Database
            from services.auth_session_service import create_session
            from services.vault_service import get_vault_service
            from flask import make_response

            username = dto.username.strip()
            password = dto.password

            with Database.transaction() as conn:
                existing = cast("tuple[int, ...]", conn.execute(
                    "SELECT COUNT(*) FROM master_account"
                ).fetchone())[0]

                if existing > 0:
                    return {"error": "Master account already exists"}, 409

                password_hash = generate_password_hash(password)
                conn.execute(
                    "INSERT INTO master_account "
                    "(username, password_hash) "
                    "VALUES (:username, :password_hash)",
                    {"username": username, "password_hash": password_hash}
                )

            vault = get_vault_service()
            try:
                vault.initialize(password)
                vault.unlock(password)
            except Exception as vault_exc:
                logger.error(
                    "[Auth] Vault initialisation failed after registration: %s", vault_exc
                )
                return {
                    "error": "Account created but vault "
                    "initialization failed"
                }, 500

            resp = make_response(jsonify({"ok": True, "vault_state": "unlocked"}), 201)
            create_session(resp)
            return resp
        except Exception as e:
            logger.error(f"[REST API] Register error: {e}")
            return {"error": "Failed to create account"}, 500


@user_auth_ns.route('/login')
class LoginResource(Resource):
    @user_auth_ns.doc(description="Verify credentials and set session cookie. Returns 401 on invalid credentials; a correct password that leaves the vault sealed is a 500.")
    @user_auth_ns.expect(_m["LoginRequest"])
    @user_auth_ns.response(200, "Login successful", _m["VaultResult"])
    @user_auth_ns.response(401, "Invalid credentials", _m["Error"])
    @user_auth_ns.response(422, "Validation failed", _m["Error"])
    @user_auth_ns.response(429, "Too many login attempts", _m["Error"])
    @user_auth_ns.response(500, "Failed to authenticate, or the vault could not be opened", _m["Error"])
    @expects(LoginRequest)
    def post(self, dto: LoginRequest) -> ResponseReturnValue:
        try:
            from services.auth_session_service import create_session
            from services.wrapper_rate_limiter import WrapperRateLimiter
            from flask import make_response

            username = dto.username.strip()
            password = dto.password

            if not WrapperRateLimiter(
                limit=LOGIN_RATE_LIMIT, window_seconds=LOGIN_RATE_WINDOW_SECONDS
            ).is_allowed(request.remote_addr or "unknown"):
                return {"error": "Too many login attempts. Try again later."}, 429

            vault_state = AuthService().login(username, password)
            if vault_state is None:
                return {"error": "Invalid credentials"}, 401

            if vault_state == "locked":
                return {"error": "The vault could not be opened"}, 500

            resp = make_response(
                jsonify({"ok": True, "vault_state": vault_state}),
                200,
            )
            create_session(resp)
            return resp
        except Exception as e:
            logger.error(f"[REST API] Login error: {e}")
            return {"error": "Failed to authenticate"}, 500


@user_auth_ns.route('/device/authorize')
class DeviceAuthorizeResource(Resource):
    @user_auth_ns.doc(description="Browser handoff for device sign-in. Validates the PKCE request, requires a session on an unlocked vault (redirects to /on-boarding/ or /login/ otherwise), then redirects to the chalie:// redirect_uri with a one-time code and the state.")
    @user_auth_ns.response(302, "Redirect to onboarding, login, or the redirect_uri with code and state")
    @user_auth_ns.response(400, "Invalid authorization request", _m["Error"])
    def get(self) -> ResponseReturnValue:
        try:
            from urllib.parse import quote
            from flask import redirect

            redirect_uri = request.args.get("redirect_uri", "")
            state = request.args.get("state", "")
            code_challenge = request.args.get("code_challenge", "")
            code_challenge_method = request.args.get("code_challenge_method", "")
            name = request.args.get("name", "")

            if (
                redirect_uri != _DEVICE_REDIRECT_URI
                or code_challenge_method != "S256"
                or not code_challenge
                or len(code_challenge) > 128
                or not name
                or len(name) > 100
            ):
                return {"error": "Invalid authorization request"}, 400

            from services.database import Database

            conn = Database.conn()
            account_count = cast("tuple[int, ...]", conn.execute(
                "SELECT COUNT(*) FROM master_account"
            ).fetchone())[0]

            target = request.path + (
                f"?{request.query_string.decode()}" if request.query_string else ""
            )
            next_url = quote(target, safe="")

            if account_count == 0:
                return redirect(f"/on-boarding/?next={next_url}")

            from services.auth_session_service import validate_session
            from services.vault_service import get_vault_service

            if not validate_session(request) or not get_vault_service().is_unlocked():
                return redirect(f"/login/?next={next_url}")

            from services.memory_client import MemoryClientService

            code = secrets.token_urlsafe(32)
            store = MemoryClientService.create_connection()
            store.setex(
                f"device_code:{code}",
                300,
                json.dumps({"challenge": code_challenge, "name": name}),
            )

            separator = "&" if "?" in redirect_uri else "?"
            return redirect(
                f"{redirect_uri}{separator}code={code}&state={quote(state)}"
            )
        except Exception as e:
            logger.error(f"[REST API] Device authorize error: {e}")
            return {"error": "Failed to authorize device"}, 500


@user_auth_ns.route('/device/token')
class DeviceTokenResource(Resource):
    @user_auth_ns.doc(description="Swap a one-time device code and its PKCE code_verifier (S256) for a long-lived per-device bearer token. The code is single-use.")
    @user_auth_ns.expect(_m["DeviceTokenRequest"])
    @user_auth_ns.response(200, "Device token issued", _m["DeviceTokenResponse"])
    @user_auth_ns.response(400, "Invalid grant", _m["Error"])
    @user_auth_ns.response(422, "Validation failed", _m["Error"])
    @user_auth_ns.response(429, "Too many attempts", _m["Error"])
    @user_auth_ns.response(500, "Failed to issue device token", _m["Error"])
    @expects(DeviceTokenRequest)
    def post(self, dto: DeviceTokenRequest) -> ResponseReturnValue:
        try:
            from services.memory_client import MemoryClientService
            from services.wrapper_auth_service import WrapperAuthService
            from services.wrapper_rate_limiter import WrapperRateLimiter

            if not WrapperRateLimiter(
                limit=LOGIN_RATE_LIMIT, window_seconds=LOGIN_RATE_WINDOW_SECONDS
            ).is_allowed(f"device_token:{request.remote_addr or 'unknown'}"):
                return {"error": "Too many attempts. Try again later."}, 429

            store = MemoryClientService.create_connection()
            key = f"device_code:{dto.code}"
            raw_entry = store.get(key)
            if not raw_entry or not store.delete(key):
                return {"error": "invalid_grant"}, 400

            entry = json.loads(raw_entry)
            verifier_digest = base64.urlsafe_b64encode(
                hashlib.sha256(dto.code_verifier.encode()).digest()
            ).rstrip(b"=").decode()
            if not hmac.compare_digest(verifier_digest, str(entry.get("challenge", ""))):
                return {"error": "invalid_grant"}, 400

            raw_token, _ = WrapperAuthService().create_token(
                name=str(entry.get("name", "")),
                metadata={"kind": "device"},
            )
            return {"token": raw_token}, 200
        except Exception as e:
            logger.exception(f"[REST API] Device token error: {e}")
            return {"error": "Failed to issue device token"}, 500


@user_auth_ns.route('/device/session')
class DeviceSessionResource(Resource):
    @user_auth_ns.doc(description="Exchange a device bearer token (Authorization: Bearer <token>) for a normal session cookie.")
    @user_auth_ns.response(200, "Session created", _m["VaultResult"])
    @user_auth_ns.response(401, "Invalid device token", _m["Error"])
    @user_auth_ns.response(429, "Too many attempts", _m["Error"])
    @user_auth_ns.response(500, "Failed to create session", _m["Error"])
    def post(self) -> ResponseReturnValue:
        try:
            from services.auth_session_service import create_session
            from services.wrapper_auth_service import WrapperAuthService
            from services.wrapper_rate_limiter import WrapperRateLimiter
            from flask import make_response

            if not WrapperRateLimiter(
                limit=LOGIN_RATE_LIMIT, window_seconds=LOGIN_RATE_WINDOW_SECONDS
            ).is_allowed(f"device_session:{request.remote_addr or 'unknown'}"):
                return {"error": "Too many attempts. Try again later."}, 429

            wrapper_id = WrapperAuthService().validate_bearer(request)
            if wrapper_id is None:
                return {"error": "invalid_token"}, 401

            resp = make_response(
                jsonify({"ok": True, "vault_state": AuthService().vault_state()}),
                200,
            )
            create_session(resp, wrapper_id=wrapper_id)
            return resp
        except Exception as e:
            logger.error(f"[REST API] Device session error: {e}")
            return {"error": "Failed to create session"}, 500


@user_auth_ns.route('/logout')
class LogoutResource(Resource):
    @require_auth
    @user_auth_ns.doc(description="Invalidate the current session and clear the cookie. Requires a live session; logging out does not lock the vault.")
    @user_auth_ns.response(200, "Logged out", _m["VaultResult"])
    @user_auth_ns.response(401, "Authentication required", _m["Error"])
    @user_auth_ns.response(500, "Failed to logout", _m["Error"])
    def post(self) -> ResponseReturnValue:
        try:
            from services.auth_session_service import destroy_session
            from flask import make_response

            resp = make_response(jsonify({"ok": True}), 200)
            destroy_session(request, resp)
            return resp
        except Exception as e:
            logger.error(f"[REST API] Logout error: {e}")
            return {"error": "Failed to logout"}, 500
