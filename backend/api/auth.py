import logging
from collections.abc import Callable
from functools import wraps
from typing import TYPE_CHECKING

from flask import g, request

if TYPE_CHECKING:
    from flask.typing import ResponseReturnValue

logger = logging.getLogger(__name__)


def _bearer_token() -> str:
    header = request.headers.get("Authorization", "")
    if not header.startswith("Bearer "):
        return ""
    return header[len("Bearer "):]


def _validate_user_token(raw: str) -> bool:
    if not raw:
        return False
    from services.auth_token_service import AuthTokenService
    return AuthTokenService().validate_access(raw)


def has_valid_user_token(raw: str | None = None) -> bool:
    return _validate_user_token(raw if raw is not None else _bearer_token())


def _wrapper_id() -> str | None:
    try:
        from services.wrapper_auth_service import WrapperAuthService
        return WrapperAuthService().validate_bearer(request)
    except Exception as e:
        logger.debug("[Auth] Bearer token validation failed: %s", e)
        return None


def bearer_rejected() -> bool:
    raw = _bearer_token()
    return bool(raw) and not _validate_user_token(raw) and not _wrapper_id()


def _guard(
    f: Callable[..., "ResponseReturnValue"], *, url_token: bool
) -> Callable[..., "ResponseReturnValue"]:
    @wraps(f)
    def decorated(*args: object, **kwargs: object) -> "ResponseReturnValue":
        raw = _bearer_token()
        if not raw and url_token:
            raw = request.args.get("access_token") or ""

        if _validate_user_token(raw):
            from services.vault_service import get_vault_service
            if not get_vault_service().is_unlocked():
                return {"error": "vault_locked"}, 401
            g.wrapper_id = None
            return f(*args, **kwargs)

        wrapper_id = _wrapper_id()
        if wrapper_id:
            g.wrapper_id = wrapper_id
            return f(*args, **kwargs)

        return {"error": "invalid_token"}, 401

    return decorated


def require_auth(f: Callable[..., "ResponseReturnValue"]) -> Callable[..., "ResponseReturnValue"]:
    return _guard(f, url_token=False)


def require_auth_url_token(
    f: Callable[..., "ResponseReturnValue"],
) -> Callable[..., "ResponseReturnValue"]:
    return _guard(f, url_token=True)