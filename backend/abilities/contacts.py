from __future__ import annotations

import json
from typing import TYPE_CHECKING, ClassVar, cast

from abilities._ability import Ability
from abilities._result import ToolResult
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.contacts_params_bag import (
    ContactsGetParams,
    ContactsListParams,
    ContactsParamsBag,
)
from contracts.params.param_bag import ParamBag
from models.contact import ContactRow

if TYPE_CHECKING:
    from controllers.message_processor import MessageProcessor


class ContactsAbility(Ability[ContactsParamsBag]):
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.PRODUCTIVITY
    NAME: ClassVar[str] = "contacts"
    CARD_OBJECT: ClassVar[tuple[str, ...]] = ("contact", "uid")
    CAPABILITY_KEY: ClassVar[str] = "mail"
    NOT_CONNECTED_HINT: ClassVar[str] = (
        "Configure the mail integration in the Brain dashboard."
    )

    PARAMS: ClassVar[type[ParamBag] | None] = ContactsParamsBag

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {
        "list": (),
        "get": (Keys.identifier,),
    }

    def get_summary(self) -> str:
        return (
            "Search and look up contacts from the connected address book (CardDAV). "
            "Available when the user asks for someone's phone number, email, or contact details."
        )

    def get_examples(self) -> list[str]:
        return [
            "find John's phone number",
            "look up Sarah's email address",
            "who is in my contacts",
            "get me the contact details for Mike",
            "search my address book for someone named Alex",
            "what's the phone number for the dentist",
            "show me all my contacts",
        ]

    def get_search_tooltip(self) -> str:
        return "contact book"

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.action: {
                "type": "string",
                "enum": ["list", "get"],
                "description": (
                    "The contacts action to perform. "
                    "list — search contacts by name or keyword, or list all contacts. "
                    "get — fetch full details for a specific contact by name or email."
                ),
            },
            Keys.query: {
                "type": "string",
                "description": "list: search query to filter contacts by name or other fields.",
            },
            Keys.limit: {
                "type": "integer",
                "description": "list: maximum number of contacts to return.",
            },
            Keys.identifier: {
                "type": "string",
                "description": "get: name or email address identifying the contact to look up.",
            },
        },
        "required": [Keys.action],
    }

    def run(self, params: ContactsParamsBag) -> ToolResult:
        if isinstance(params, ContactsListParams):
            return self._list(params)
        if isinstance(params, ContactsGetParams):
            return self._get(params)
        return ToolResult.err(
            f"Unknown {self.NAME} params bag: {type(params).__name__}.",
            code="unknown-action",
            valid=("list", "get"),
        )

    def _list(self, params: ContactsListParams) -> ToolResult:
        from capabilities.contact_resolver import _parse_contact_row, resolve

        not_connected = self._not_connected("list")
        if not_connected is not None:
            return not_connected

        mp = cast("MessageProcessor", self.mp)
        limit = params.limit
        query = params.query

        if query:
            contacts = resolve(mp.config.user_id, query, limit=limit)
        else:
            rows = [
                r.to_dict()
                for r in ContactRow.live(mp.config.user_id).order_by("key ASC").limit(limit).get()
            ]
            contacts = [
                c
                for c in (
                    _parse_contact_row(cast(str, r.get("key", "")), cast(str, r.get("value", "")))
                    for r in rows
                )
                if c is not None
            ]

        if not contacts:
            return ToolResult.no_results(action="list")

        body = {
            "action_performed": "list",
            "contacts": contacts,
            "count": len(contacts),
        }
        return ToolResult.ok(
            body,
            rich=dict(body),
            action="list",
            count=len(contacts),
        )

    def _get(self, params: ContactsGetParams) -> ToolResult:
        from capabilities.contact_resolver import resolve

        not_connected = self._not_connected("get")
        if not_connected is not None:
            return not_connected

        mp = cast("MessageProcessor", self.mp)
        identifier = params.identifier
        candidates = resolve(mp.config.user_id, identifier, limit=5)

        if not candidates:
            return ToolResult.err(
                f"No contact matching {identifier!r} was found.",
                code="not-found",
                hint=f"call {self.NAME} with action=list to see what exists.",
                action="get",
            )

        relevant = [c for c in candidates if _is_relevant(identifier, c)]

        if len(relevant) == 1:
            body = {"action_performed": "get", "contact": relevant[0]}
            return ToolResult.ok(body, rich=dict(body), action="get")

        if len(relevant) >= 2:
            rows = [{"id": _contact_id(c), "name": _contact_name(c)} for c in relevant]
            return ToolResult.err(
                f"Multiple contacts match {identifier!r}: {json.dumps(rows, ensure_ascii=False)}.",
                code="ambiguous-match",
                hint="re-issue with the exact full name or email.",
                action="get",
            )

        names = ", ".join(_contact_name(c) for c in candidates[:3])
        return ToolResult.err(
            f"No exact contact match for {identifier!r}.",
            code="not-found",
            hint=f"closest matches: {names} — re-issue with the exact name or email.",
            action="get",
        )

    def _not_connected(self, action: str) -> "ToolResult | None":
        from capabilities import load_capabilities

        mp = self.mp
        cap = load_capabilities(mp.config.user_id).get(self.CAPABILITY_KEY) if mp is not None else None
        if cap is None or not cap.is_connected():
            return ToolResult.err(
                f"{self.NAME.capitalize()} capability not connected.",
                code="not-connected",
                hint=self.NOT_CONNECTED_HINT,
                action=action,
            )
        return None


def _is_relevant(identifier: str, contact: dict[str, object]) -> bool:
    needle = identifier.strip().lower()
    if not needle:
        return False

    name = _contact_name(contact).strip().lower()
    nickname = (cast(str, contact.get("nickname")) or "").strip().lower()
    if needle in {name, nickname}:
        return True

    for email in cast("list[dict[str, object]]", contact.get("emails") or []):
        value = (cast(str, email.get("value")) or "").strip().lower()
        if value and needle == value:
            return True
    legacy_email = (cast(str, contact.get("email")) or "").strip().lower()
    if legacy_email and needle == legacy_email:
        return True

    if name:
        name_words = name.split()
        return all(
            any(word.startswith(token) for word in name_words)
            for token in needle.split()
        )
    return False


def _contact_name(contact: dict[str, object]) -> str:
    return (cast(str, contact.get("fn")) or cast(str, contact.get("name")) or "").strip()


def _contact_id(contact: dict[str, object]) -> str:
    return (
        cast(str, contact.get("uid"))
        or _contact_name(contact)
        or cast(str, contact.get("email") or "")
    )
