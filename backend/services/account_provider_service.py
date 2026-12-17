from __future__ import annotations

from typing import cast

from contracts.constants.auth import MASTER_USER_ID
from models.account_provider import AccountProvider
from models.provider import Provider
from models.setting import Setting
from services.database import Database


class AccountProviderService:
    """Per-account provider access: the master keeps every provider."""

    def allowed_provider_ids(self, user_id: int) -> list[int]:
        if user_id == MASTER_USER_ID:
            return cast("list[int]", Provider.order_by("id").pluck("id"))
        granted = cast(
            "list[int]",
            AccountProvider.filter("user_id", user_id).pluck("provider_id"),
        )
        if granted:
            existing = set(cast("list[int]", Provider.filter_in("id", granted).pluck("id")))
            allowed = sorted(provider_id for provider_id in granted if provider_id in existing)
            if allowed:
                return allowed
        default = self._default_provider_id()
        if default is not None:
            return [default]
        first = Provider.order_by("id").first()
        if first is None or first.id is None:
            return []
        return [int(first.id)]

    def set_allowed(self, user_id: int, provider_ids: list[int]) -> None:
        unique = list(dict.fromkeys(provider_ids))
        if not unique:
            raise ValueError("an account needs at least one provider")
        existing = set(cast("list[int]", Provider.filter_in("id", unique).pluck("id")))
        missing = [provider_id for provider_id in unique if provider_id not in existing]
        if missing:
            raise ValueError(f"unknown provider id {missing[0]}")
        with Database.transaction() as conn:
            conn.execute("DELETE FROM account_providers WHERE user_id = ?", (user_id,))
            conn.executemany(
                "INSERT INTO account_providers (user_id, provider_id) VALUES (?, ?)",
                [(user_id, provider_id) for provider_id in unique],
            )

    def seed_account(self, user_id: int) -> None:
        default = self._default_provider_id()
        if default is not None:
            self.set_allowed(user_id, [default])

    @staticmethod
    def _default_provider_id() -> int | None:
        value = Setting.get_value("selected_provider_id")
        if not value:
            return None
        try:
            provider_id = int(value)
        except ValueError:
            return None
        return provider_id if Provider.get(provider_id) is not None else None