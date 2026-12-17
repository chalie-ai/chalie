from __future__ import annotations

from typing import ClassVar

from models.model import Model


class AccountProvider(Model):
    """One ``account_providers`` row: a provider an account may run chat on."""

    __columns__: ClassVar[tuple[str, ...]] = ("user_id", "provider_id")

    @classmethod
    def get_table(cls) -> str:
        return "account_providers"

    user_id: int
    provider_id: int