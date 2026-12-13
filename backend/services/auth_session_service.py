import hashlib
import logging
import secrets

from flask import Request, Response

from contracts.constants.auth import SESSION_COOKIE_NAME, SESSION_KEY_PREFIX, SESSION_TTL
from services.time_utils import utc_now

logger = logging.getLogger(__name__)


def _hash_session_token(raw_token: str) -> str:
    return hashlib.sha256(raw_token.encode('utf-8')).hexdigest()


def _memory_key(raw_token: str) -> str:
    return f"{SESSION_KEY_PREFIX}{_hash_session_token(raw_token)}"


def _persist_session_to_sqlite(token: str, wrapper_id: str | None = None) -> None:
    try:
        from services.database import Database
        with Database.transaction() as conn:
            conn.execute(
                """INSERT OR REPLACE INTO auth_sessions (token, created_at, expires_at, wrapper_id)
                   VALUES (?, ?, datetime('now', '+30 days'), ?)""",
                (_hash_session_token(token), utc_now().isoformat(), wrapper_id)
            )
    except Exception as e:
        logger.exception(f"[Session] SQLite persist failed: {e}")


def _delete_session_from_sqlite(token: str) -> None:
    try:
        from services.database import Database
        with Database.transaction() as conn:
            conn.execute("DELETE FROM auth_sessions WHERE token = ?", (_hash_session_token(token),))
    except Exception as e:
        logger.debug(f"[Session] SQLite delete failed: {e}")


def _validate_session_in_sqlite(token: str) -> bool:
    try:
        from services.database import Database
        rows = Database.conn().execute(
            """SELECT token FROM auth_sessions
               WHERE token = ? AND expires_at > datetime('now')
               LIMIT 1""",
            (_hash_session_token(token),)
        ).fetchall()
        if rows:
            from services.memory_client import MemoryClientService
            store = MemoryClientService.create_connection()
            store.setex(_memory_key(token), SESSION_TTL, "1")
            logger.info("[Session] Rehydrated session from SQLite (post-restart)")
            return True
        return False
    except Exception as e:
        logger.exception(f"[Session] SQLite validate failed: {e}")
        return False


def _cookie_secure() -> bool:
    from models.setting import Setting
    return Setting.get_bool(Setting.SSL_ENABLED)


def create_session(response: Response, wrapper_id: str | None = None) -> str:
    from services.memory_client import MemoryClientService

    token = secrets.token_urlsafe(32)
    store = MemoryClientService.create_connection()
    store.setex(_memory_key(token), SESSION_TTL, "1")

    _persist_session_to_sqlite(token, wrapper_id)

    response.set_cookie(
        SESSION_COOKIE_NAME,
        token,
        max_age=SESSION_TTL,
        httponly=True,
        samesite='Lax',
        secure=_cookie_secure(),
    )
    logger.info("[Session] Created new session")
    return token


def validate_session(request: Request) -> bool:
    from flask import g
    from services.memory_client import MemoryClientService

    if getattr(g, "preflight_login", False):
        return True

    token = request.cookies.get(SESSION_COOKIE_NAME)
    if not token:
        return False

    store = MemoryClientService.create_connection()
    key = _memory_key(token)
    exists = store.exists(key)
    if exists:
        store.expire(key, SESSION_TTL)
        return True

    return _validate_session_in_sqlite(token)


def destroy_session(request: Request, response: Response) -> None:
    from services.memory_client import MemoryClientService

    token = request.cookies.get(SESSION_COOKIE_NAME)
    if token:
        store = MemoryClientService.create_connection()
        store.delete(_memory_key(token))
        _delete_session_from_sqlite(token)
    response.delete_cookie(SESSION_COOKIE_NAME)
    logger.info("[Session] Destroyed session")


def destroy_device_sessions(wrapper_id: str) -> None:
    from services.database import Database
    from services.memory_client import MemoryClientService

    with Database.transaction() as conn:
        hashes = [
            str(row[0])
            for row in conn.execute(
                "SELECT token FROM auth_sessions WHERE wrapper_id = ?", (wrapper_id,)
            ).fetchall()
        ]
        conn.execute("DELETE FROM auth_sessions WHERE wrapper_id = ?", (wrapper_id,))
    if hashes:
        MemoryClientService.create_connection().delete(
            *(f"{SESSION_KEY_PREFIX}{digest}" for digest in hashes)
        )
    logger.info("[Session] Destroyed %d device session(s)", len(hashes))


def cleanup_expired_sessions() -> None:
    try:
        from services.database import Database
        with Database.transaction() as conn:
            conn.execute("DELETE FROM auth_sessions WHERE expires_at <= datetime('now')")
    except Exception as e:
        logger.debug(f"[Session] Expired session cleanup failed: {e}")