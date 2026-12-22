import base64
import hashlib
import hmac
import json
import logging
import secrets
import sqlite3
import uuid
from datetime import timedelta
from typing import cast

from contracts.constants.auth import (
    ACCESS_TOKEN_KEY_PREFIX,
    ACCESS_TOKEN_TTL,
    REFRESH_REUSE_GRACE,
    REFRESH_TOKEN_TTL,
)
from services.database import Database
from services.log_utils import safe
from services.memory_client import MemoryClientService
from services.time_utils import parse_utc, utc_now

logger = logging.getLogger(__name__)

_CODE_TTL_SECONDS = 300
_CLIENT_ADDRESS_MAX_LOG_LEN = 64
_USER_AGENT_MAX_LOG_LEN = 256


def _hash_token(raw_token: str) -> str:
    return hashlib.sha256(raw_token.encode("utf-8")).hexdigest()


class AuthTokenService:
    """OAuth 2.0 access/refresh token issuance and validation — reaches the
    DB through the static :class:`~services.database.Database` gateway."""

    def issue(self, user_id: int, family: str | None = None) -> dict[str, object]:
        resolved_family = family or uuid.uuid4().hex
        now = utc_now()
        access_raw = secrets.token_urlsafe(48)
        refresh_raw = secrets.token_urlsafe(48)
        access_hash = _hash_token(access_raw)
        refresh_hash = _hash_token(refresh_raw)

        with Database.transaction() as conn:
            conn.execute(
                """
                INSERT INTO auth_tokens
                    (user_id, token_hash, kind, family, created_at, expires_at)
                VALUES (?, ?, 'access', ?, ?, ?)
                """,
                (
                    user_id,
                    access_hash,
                    resolved_family,
                    now.isoformat(),
                    (now + timedelta(seconds=ACCESS_TOKEN_TTL)).isoformat(),
                ),
            )
            conn.execute(
                """
                INSERT INTO auth_tokens
                    (user_id, token_hash, kind, family, created_at, expires_at)
                VALUES (?, ?, 'refresh', ?, ?, ?)
                """,
                (
                    user_id,
                    refresh_hash,
                    resolved_family,
                    now.isoformat(),
                    (now + timedelta(seconds=REFRESH_TOKEN_TTL)).isoformat(),
                ),
            )

        MemoryClientService.create_connection().setex(
            f"{ACCESS_TOKEN_KEY_PREFIX}{access_hash}", ACCESS_TOKEN_TTL, str(user_id)
        )

        logger.info("[AuthToken] Issued token pair: family=%s", safe(resolved_family))
        return {
            "access_token": access_raw,
            "token_type": "Bearer",
            "expires_in": ACCESS_TOKEN_TTL,
            "refresh_token": refresh_raw,
        }

    def validate_access(self, raw: str) -> int | None:
        access_hash = _hash_token(raw)
        store = MemoryClientService.create_connection()
        cache_key = f"{ACCESS_TOKEN_KEY_PREFIX}{access_hash}"
        cached = store.get(cache_key)
        if cached:
            return int(cached)

        conn = Database.conn()
        row = conn.execute(
            """
            SELECT expires_at, user_id FROM auth_tokens
            WHERE token_hash = ? AND kind = 'access'
            """,
            (access_hash,),
        ).fetchone()
        if row is None:
            return None

        remaining = int((parse_utc(cast(str, row[0])) - utc_now()).total_seconds())
        if remaining <= 0:
            return None

        user_id = cast(int, row[1])
        store.setex(cache_key, remaining, str(user_id))
        return user_id

    def refresh(
        self, raw_refresh: str, client_address: str, user_agent: str
    ) -> dict[str, object] | None:
        refresh_hash = _hash_token(raw_refresh)

        with Database.transaction() as conn:
            row = conn.execute(
                """
                SELECT family, rotated_at, expires_at, user_id FROM auth_tokens
                WHERE token_hash = ? AND kind = 'refresh'
                """,
                (refresh_hash,),
            ).fetchone()
            if row is None:
                return None

            family = cast(str, row[0])
            rotated_at = row[1]
            expires_at = parse_utc(cast(str, row[2]))
            user_id = cast(int, row[3])

            if expires_at <= utc_now():
                return None

            if rotated_at is not None:
                rotated_age = (utc_now() - parse_utc(cast(str, rotated_at))).total_seconds()
                if rotated_age < REFRESH_REUSE_GRACE:
                    return self.issue(user_id, family=family)
                self._drop_family(conn, family)
                logger.warning(
                    "[AuthToken] Rotated refresh token reused; family dropped: "
                    "family=%s client=%r user_agent=%r",
                    safe(family),
                    safe(client_address)[:_CLIENT_ADDRESS_MAX_LOG_LEN],
                    safe(user_agent)[:_USER_AGENT_MAX_LOG_LEN],
                )
                return None

            conn.execute(
                "UPDATE auth_tokens SET rotated_at = ? WHERE token_hash = ?",
                (utc_now().isoformat(), refresh_hash),
            )
            return self.issue(user_id, family=family)

    def end_family(self, raw_refresh: str) -> None:
        refresh_hash = _hash_token(raw_refresh)

        with Database.transaction() as conn:
            row = conn.execute(
                "SELECT family FROM auth_tokens WHERE token_hash = ? AND kind = 'refresh'",
                (refresh_hash,),
            ).fetchone()
            if row is None:
                return
            self._drop_family(conn, cast(str, row[0]))

    def end_user(self, user_id: int) -> None:
        with Database.transaction() as conn:
            families = [
                cast(str, row[0])
                for row in conn.execute(
                    "SELECT DISTINCT family FROM auth_tokens WHERE user_id = ?",
                    (user_id,),
                ).fetchall()
            ]
            for family in families:
                self._drop_family(conn, family)

    def cleanup_expired(self) -> None:
        with Database.transaction() as conn:
            conn.execute(
                "DELETE FROM auth_tokens WHERE expires_at < ?",
                (utc_now().isoformat(),),
            )

    def create_code(self, challenge: str, redirect_uri: str, user_id: int) -> str:
        code = secrets.token_urlsafe(32)
        store = MemoryClientService.create_connection()
        store.setex(
            f"auth_code:{code}",
            _CODE_TTL_SECONDS,
            json.dumps(
                {"challenge": challenge, "redirect_uri": redirect_uri, "user_id": user_id}
            ),
        )
        return code

    def redeem_code(
        self, code: str, verifier: str, redirect_uri: str
    ) -> dict[str, object] | None:
        store = MemoryClientService.create_connection()
        key = f"auth_code:{code}"
        raw_entry = store.get(key)
        if not raw_entry or not store.delete(key):
            return None

        entry = json.loads(raw_entry)
        if str(entry.get("redirect_uri", "")) != redirect_uri:
            return None

        verifier_digest = base64.urlsafe_b64encode(
            hashlib.sha256(verifier.encode("utf-8")).digest()
        ).rstrip(b"=").decode()
        if not hmac.compare_digest(verifier_digest, str(entry.get("challenge", ""))):
            return None

        return self.issue(cast(int, entry["user_id"]))

    def _drop_family(self, conn: sqlite3.Connection, family: str) -> None:
        access_hashes = [
            cast(str, row[0])
            for row in conn.execute(
                "SELECT token_hash FROM auth_tokens WHERE family = ? AND kind = 'access'",
                (family,),
            ).fetchall()
        ]
        conn.execute("DELETE FROM auth_tokens WHERE family = ?", (family,))
        store = MemoryClientService.create_connection()
        for access_hash in access_hashes:
            store.delete(f"{ACCESS_TOKEN_KEY_PREFIX}{access_hash}")