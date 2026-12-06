"""
Session-based authentication middleware with bearer token support.

Decorator @require_auth checks for a valid chalie_session cookie first,
then falls back to a Bearer token via WrapperAuthService.
Sessions live in MemoryStore with a SQLite fallback, via
services.auth_session_service.

``require_session`` is kept as a backward-compatible alias for
``require_auth``.
"""

import logging
from collections.abc import Callable
from functools import wraps
from typing import TYPE_CHECKING

from flask import request, g

if TYPE_CHECKING:
    from flask.typing import ResponseReturnValue

logger = logging.getLogger(__name__)


def require_auth(f: Callable[..., "ResponseReturnValue"]) -> Callable[..., "ResponseReturnValue"]:
    """Decorator that enforces authentication via cookie session or bearer token.

    Tries the cookie session first, then a ``Bearer <token>`` header via
    ``WrapperAuthService``. Both refuse while the vault is sealed —
    ``validate_session`` checks it for the cookie, and the bearer path checks
    it here. On bearer success, ``g.wrapper_id`` is set to the wrapper's
    stable identifier; for cookie auth it is ``None``.

    Returns 401 when both methods fail.
    """
    @wraps(f)
    def decorated(*args: object, **kwargs: object) -> "ResponseReturnValue":
        from services.vault_service import get_vault_service
        from services.auth_session_service import validate_session

        # Try cookie session first
        if validate_session(request):
            g.wrapper_id = None
            return f(*args, **kwargs)

        if not get_vault_service().is_unlocked():
            return {"error": "Authentication required"}, 401

        # Try bearer token
        try:
            from services.wrapper_auth_service import WrapperAuthService
            svc = WrapperAuthService()
            wrapper_id = svc.validate_bearer(request)
            if wrapper_id:
                g.wrapper_id = wrapper_id
                return f(*args, **kwargs)
        except Exception as e:
            logger.debug("[Auth] Bearer token validation failed: %s", e)

        return {"error": "Authentication required"}, 401

    return decorated


# Backward-compatible alias
require_session = require_auth
