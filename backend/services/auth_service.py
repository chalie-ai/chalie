import logging
from dataclasses import dataclass

from werkzeug.security import check_password_hash

logger = logging.getLogger(__name__)

OUTCOME_UNLOCKED = "unlocked"
OUTCOME_LOCKED = "locked"
OUTCOME_DEACTIVATED = "deactivated"


@dataclass(frozen=True)
class LoginResult:
    """Credential-check outcome for one account."""

    user_id: int
    outcome: str


class AuthService:
    """Account login. Database, vault and capability imports are function-local."""

    def login(self, username: str, password: str) -> LoginResult | None:
        from models.user import User
        from services.vault_service import (
            get_vault_service,
            OUTCOME_UNLOCKED as VAULT_OUTCOME_UNLOCKED,
            OUTCOME_RESTORED as VAULT_OUTCOME_RESTORED,
        )

        user = User.by_username(username)
        if (
            user is None
            or user.id is None
            or not check_password_hash(user.password_hash, password)
        ):
            return None
        user_id = int(user.id)

        if user.active == 0:
            return LoginResult(user_id=user_id, outcome=OUTCOME_DEACTIVATED)

        try:
            vault_outcome = get_vault_service().unlock_or_restore(user_id, password)
        except Exception as exc:
            logger.error("[Auth] Vault open failed unexpectedly during login: %s", exc)
            return LoginResult(user_id=user_id, outcome=OUTCOME_LOCKED)

        if vault_outcome not in (VAULT_OUTCOME_UNLOCKED, VAULT_OUTCOME_RESTORED):
            logger.error(
                "[Auth] Vault did not open (%s) — the account and its key backups "
                "are left intact; this needs operator intervention.", vault_outcome,
            )
            return LoginResult(user_id=user_id, outcome=OUTCOME_LOCKED)

        self._after_unlock()
        return LoginResult(user_id=user_id, outcome=OUTCOME_UNLOCKED)

    def unlock_at_start(self) -> bool:
        try:
            from services.vault_service import get_vault_service
            if not get_vault_service().unlock_from_key_file():
                logger.info("[Auth] Vault stays locked until a password sign-in")
                return False
            return True
        except Exception as exc:
            logger.error("[Auth] Startup key-file unlock failed: %s", exc)
            return False

    def vault_state(self) -> str:
        try:
            from services.vault_service import get_vault_service
            return get_vault_service().get_state()
        except Exception as exc:
            logger.warning("[Auth] vault state check failed: %s", exc)
            return "uninitialized"

    def _after_unlock(self) -> None:
        self._reconnect_capabilities()

        from models.message_queue import MessageQueue
        from controllers.message_processor import MessageProcessor
        for channel in MessageQueue.channels():
            MessageProcessor.drain(channel)

    def _reconnect_capabilities(self) -> None:
        try:
            from capabilities import load_capabilities

            capabilities = load_capabilities()
            reconnected = 0
            for cap in capabilities.values():
                if cap.connect():
                    reconnected += 1
            logger.info(
                "[Auth] Post-unlock capability reconnect: %d/%d capabilities active",
                reconnected,
                len(capabilities),
            )
        except Exception as exc:
            logger.warning("[Auth] Post-unlock capability reconnect failed: %s", exc)