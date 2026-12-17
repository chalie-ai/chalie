from __future__ import annotations

from typing import TYPE_CHECKING

from models.contact import ContactRow

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor


class ContactService:
    """Store, or reinforce, one contact row."""

    def __init__(self, mp: "MessageProcessor | None" = None) -> None:
        self.mp = mp

    def store(self, user_id: int, key: str, value: str, source: str | None = None) -> ContactRow:
        return ContactRow.store(user_id, key, value, source=source)
