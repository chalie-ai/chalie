import logging
from typing import cast
from urllib.parse import quote

from flask import jsonify, make_response, request
from flask.typing import ResponseReturnValue
from flask_restx import Namespace, Resource
from werkzeug.security import generate_password_hash

from models.user import User
from services.auth_service import (
    AuthService,
    OUTCOME_DEACTIVATED,
    OUTCOME_LOCKED,
    OUTCOME_UNLOCKED,
)
from contracts.constants.auth import LOGIN_RATE_LIMIT, LOGIN_RATE_WINDOW_SECONDS, MASTER_USER_ID
from services.auth_token_service import AuthTokenService
from .auth import bearer_rejected
from .dto import Error, expects, responds, register_dto
from .dto.auth import (
    AuthAccount,
    AuthStatus,
    AuthorizeRequest,
    AuthorizeResponse,
    LoginRequest,
    LogoutRequest,
    LogoutResponse,
    RegisterRequest,
    TokenResponse,
)


logger = logging.getLogger(__name__)

user_auth_ns = Namespace('user_auth', description='Master account authentication', path='/api/auth')

register_dto(
    user_auth_ns,
    AuthStatus,
    RegisterRequest,
    LoginRequest,
    AuthorizeRequest,
    AuthorizeResponse,
    LogoutRequest,
    LogoutResponse,
    TokenResponse,
    Error,
)

_m = user_auth_ns.models

_APP_REDIRECT_URI = "chalie://auth"


@user_auth_ns.route('/status')
class AuthStatusResource(Resource):
    @user_auth_ns.doc(description="Check whether master account exists, providers are configured, and the caller holds a valid bearer token; returns vault_state and, when a valid user token is presented, the signed-in account (id, username, name, avatar, is_master).")
    @user_auth_ns.response(200, "Auth status", _m["AuthStatus"])
    @user_auth_ns.response(401, "Invalid bearer token", _m["Error"])
    @user_auth_ns.response(500, "Failed to check auth status", _m["Error"])
    @responds(AuthStatus)
    def get(self) -> AuthStatus | ResponseReturnValue:
        if bearer_rejected():
            return {"error": "invalid_token"}, 401
        try:
            from services.database import Database

            auth_header = request.headers.get("Authorization", "")
            raw_token = (
                auth_header[len("Bearer "):]
                if auth_header.startswith("Bearer ")
                else ""
            )
            token_user_id = (
                AuthTokenService().validate_access(raw_token) if raw_token else None
            )
            has_session = token_user_id is not None

            conn = Database.conn()
            account_count = cast("tuple[int, ...]", conn.execute(
                "SELECT COUNT(*) FROM users WHERE id = ?", (MASTER_USER_ID,)
            ).fetchone())[0]
            provider_count = cast("tuple[int, ...]", conn.execute(
                "SELECT COUNT(*) FROM providers"
            ).fetchone())[0]

            vault_state = AuthService().vault_state()

            try:
                from services.provider_db_service import ProviderDbService
                has_vision = (
                    ProviderDbService().get_vision_provider()
                    is not None
                )
            except Exception:
                has_vision = False

            account = None
            if token_user_id is not None:
                row = conn.execute(
                    "SELECT id, username, name, avatar FROM users WHERE id = ?",
                    (token_user_id,),
                ).fetchone()
                if row is not None:
                    account = AuthAccount(
                        id=int(cast(int, row[0])),
                        username=str(row[1]),
                        name=str(row[2]) if row[2] is not None else None,
                        avatar=str(row[3]),
                        is_master=token_user_id == MASTER_USER_ID,
                    )

            return AuthStatus(
                has_master_account=account_count > 0,
                has_providers=provider_count > 0,
                has_session=has_session,
                vault_state=vault_state,
                has_vision_provider=has_vision,
                account=account,
            )
        except Exception as e:
            logger.error(f"[REST API] Auth status error: {e}")
            return {"error": "Failed to check auth status"}, 500


@user_auth_ns.route('/register')
class RegisterResource(Resource):
    @user_auth_ns.doc(description="Create master account. Fails (409) if one exists. The vault is initialised and immediately unlocked; returns OAuth 2.0 tokens on success.")
    @user_auth_ns.expect(_m["RegisterRequest"])
    @user_auth_ns.response(201, "Account created", _m["TokenResponse"])
    @user_auth_ns.response(409, "Master account already exists", _m["Error"])
    @user_auth_ns.response(422, "Validation failed", _m["Error"])
    @user_auth_ns.response(500, "Failed to create account", _m["Error"])
    @expects(RegisterRequest)
    def post(self, dto: RegisterRequest) -> ResponseReturnValue:
        try:
            from services.database import Database
            from services.vault_service import get_vault_service

            username = dto.username.strip()
            password = dto.password

            with Database.transaction() as conn:
                existing = cast("tuple[int, ...]", conn.execute(
                    "SELECT COUNT(*) FROM users WHERE id = ?", (MASTER_USER_ID,)
                ).fetchone())[0]

                if existing > 0:
                    return {"error": "Master account already exists"}, 409

                password_hash = generate_password_hash(password)
                cursor = conn.execute(
                    "INSERT INTO users (username, password_hash, avatar) "
                    "VALUES (?, ?, ?)",
                    (username, password_hash, User.random_avatar()),
                )
                user_id = int(cursor.lastrowid or 0)

            vault = get_vault_service()
            try:
                vault.initialize(user_id, password)
            except Exception as vault_exc:
                logger.error(
                    "[Auth] Vault initialisation failed after registration: %s", vault_exc
                )
                return {
                    "error": "Account created but vault "
                    "initialization failed"
                }, 500

            return {**AuthTokenService().issue(user_id), "vault_state": "unlocked"}, 201
        except Exception as e:
            logger.error(f"[REST API] Register error: {e}")
            return {"error": "Failed to create account"}, 500


@user_auth_ns.route('/login')
class LoginResource(Resource):
    @user_auth_ns.doc(description="Verify credentials and issue OAuth 2.0 tokens. Returns 401 on invalid credentials, 403 when the account is deactivated, and 500 for a correct password that leaves the vault sealed.")
    @user_auth_ns.expect(_m["LoginRequest"])
    @user_auth_ns.response(200, "Login successful", _m["TokenResponse"])
    @user_auth_ns.response(401, "Invalid credentials", _m["Error"])
    @user_auth_ns.response(403, "Account deactivated", _m["Error"])
    @user_auth_ns.response(422, "Validation failed", _m["Error"])
    @user_auth_ns.response(429, "Too many login attempts", _m["Error"])
    @user_auth_ns.response(500, "Failed to authenticate, or the vault could not be opened", _m["Error"])
    @expects(LoginRequest)
    def post(self, dto: LoginRequest) -> ResponseReturnValue:
        try:
            from services.wrapper_rate_limiter import WrapperRateLimiter

            username = dto.username.strip()
            password = dto.password

            if not WrapperRateLimiter(
                limit=LOGIN_RATE_LIMIT, window_seconds=LOGIN_RATE_WINDOW_SECONDS
            ).is_allowed(request.remote_addr or "unknown"):
                return {"error": "Too many login attempts. Try again later."}, 429

            login_result = AuthService().login(username, password)
            if login_result is None:
                return {"error": "Invalid credentials"}, 401

            if login_result.outcome == OUTCOME_DEACTIVATED:
                return {"error": "account_deactivated"}, 403

            if login_result.outcome == OUTCOME_LOCKED:
                return {"error": "The vault could not be opened"}, 500

            return {
                **AuthTokenService().issue(login_result.user_id),
                "vault_state": OUTCOME_UNLOCKED,
            }, 200
        except Exception as e:
            logger.error(f"[REST API] Login error: {e}")
            return {"error": "Failed to authenticate"}, 500


@user_auth_ns.route('/authorize')
class AuthorizeResource(Resource):
    @user_auth_ns.doc(description="Exchange a valid user access token (Authorization: Bearer) for a one-time PKCE authorization code, returned as a chalie:// redirect carrying the code and the state.")
    @user_auth_ns.expect(_m["AuthorizeRequest"])
    @user_auth_ns.response(200, "Authorization code issued", _m["AuthorizeResponse"])
    @user_auth_ns.response(400, "Invalid authorization request", _m["Error"])
    @user_auth_ns.response(401, "Invalid access token", _m["Error"])
    @user_auth_ns.response(422, "Validation failed", _m["Error"])
    @user_auth_ns.response(500, "Failed to authorize", _m["Error"])
    @expects(AuthorizeRequest)
    def post(self, dto: AuthorizeRequest) -> ResponseReturnValue:
        try:
            auth_header = request.headers.get("Authorization", "")
            raw_token = (
                auth_header[len("Bearer "):]
                if auth_header.startswith("Bearer ")
                else ""
            )
            if not raw_token:
                return {"error": "invalid_token"}, 401
            user_id = AuthTokenService().validate_access(raw_token)
            if user_id is None:
                return {"error": "invalid_token"}, 401

            if (
                dto.redirect_uri != _APP_REDIRECT_URI
                or dto.code_challenge_method != "S256"
                or not 43 <= len(dto.code_challenge) <= 128
            ):
                return {"error": "invalid_request"}, 400

            code = AuthTokenService().create_code(
                dto.code_challenge, dto.redirect_uri, user_id
            )
            return {
                "redirect": (
                    f"{_APP_REDIRECT_URI}?code={code}"
                    f"&state={quote(dto.state, safe='')}"
                )
            }, 200
        except Exception as e:
            logger.error(f"[REST API] Authorize error: {e}")
            return {"error": "Failed to authorize"}, 500


@user_auth_ns.route('/token')
class TokenResource(Resource):
    @user_auth_ns.doc(description="OAuth 2.0 token endpoint. authorization_code grants take code, code_verifier (PKCE S256) and redirect_uri; refresh_token grants rotate the refresh token, and reusing a rotated one drops the whole token family. Accepts form-encoded or JSON bodies; responses are never cached.")
    @user_auth_ns.response(200, "Tokens issued", _m["TokenResponse"])
    @user_auth_ns.response(400, "Invalid grant or request", _m["Error"])
    @user_auth_ns.response(429, "Too many attempts", _m["Error"])
    @user_auth_ns.response(500, "Failed to issue tokens", _m["Error"])
    def post(self) -> ResponseReturnValue:
        try:
            from services.wrapper_rate_limiter import WrapperRateLimiter

            if not WrapperRateLimiter(
                limit=LOGIN_RATE_LIMIT, window_seconds=LOGIN_RATE_WINDOW_SECONDS
            ).is_allowed(f"token:{request.remote_addr or 'unknown'}"):
                return {"error": "Too many attempts. Try again later."}, 429

            payload: dict[str, str] = dict(request.form)
            if not payload:
                payload = cast("dict[str, str]", request.get_json(silent=True) or {})

            grant_type = payload.get("grant_type", "")
            if grant_type == "authorization_code":
                code = payload.get("code", "")
                code_verifier = payload.get("code_verifier", "")
                redirect_uri = payload.get("redirect_uri", "")
                if not code or not code_verifier or not redirect_uri:
                    return self._no_store({"error": "invalid_request"}, 400)
                tokens = AuthTokenService().redeem_code(code, code_verifier, redirect_uri)
                if tokens is None:
                    return self._no_store({"error": "invalid_grant"}, 400)
                return self._no_store({**tokens, "vault_state": AuthService().vault_state()}, 200)

            if grant_type == "refresh_token":
                refresh_token = payload.get("refresh_token", "")
                if not refresh_token:
                    return self._no_store({"error": "invalid_request"}, 400)
                tokens = AuthTokenService().refresh(refresh_token)
                if tokens is None:
                    return self._no_store({"error": "invalid_grant"}, 400)
                return self._no_store({**tokens, "vault_state": AuthService().vault_state()}, 200)

            return self._no_store({"error": "unsupported_grant_type"}, 400)
        except Exception as e:
            logger.error(f"[REST API] Token error: {e}")
            return {"error": "Failed to issue tokens"}, 500

    @staticmethod
    def _no_store(body: dict[str, object], status: int) -> ResponseReturnValue:
        resp = make_response(jsonify(body), status)
        resp.headers["Cache-Control"] = "no-store"
        resp.headers["Pragma"] = "no-cache"
        return resp


@user_auth_ns.route('/logout')
class LogoutResource(Resource):
    @user_auth_ns.doc(description="End the caller's token family: the presented refresh token and every access token issued from it stop working. No bearer auth required beyond holding the refresh token.")
    @user_auth_ns.expect(_m["LogoutRequest"])
    @user_auth_ns.response(200, "Logged out", _m["LogoutResponse"])
    @user_auth_ns.response(422, "Validation failed", _m["Error"])
    @user_auth_ns.response(500, "Failed to logout", _m["Error"])
    @expects(LogoutRequest)
    def post(self, dto: LogoutRequest) -> ResponseReturnValue:
        try:
            AuthTokenService().end_family(dto.refresh_token)
            return {"ok": True}, 200
        except Exception as e:
            logger.error(f"[REST API] Logout error: {e}")
            return {"error": "Failed to logout"}, 500