import logging
from collections.abc import Callable
from functools import wraps
from typing import TYPE_CHECKING

from flask import request, g

if TYPE_CHECKING:
    from flask.typing import ResponseReturnValue

logger = logging.getLogger(__name__)


def require_auth(f: Callable[..., "ResponseReturnValue"]) -> Callable[..., "ResponseReturnValue"]:
    @wraps(f)
    def decorated(*args: object, **kwargs: object) -> "ResponseReturnValue":
        from services.auth_session_service import validate_session

        if validate_session(request):
            g.wrapper_id = None
            return f(*args, **kwargs)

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


require_session = require_auth
