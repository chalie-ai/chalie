from __future__ import annotations

import json
import logging
from typing import cast

from models.contact import ContactRow
from services.contact_service import ContactService

logger = logging.getLogger(__name__)

_CONTACT_KEY_PREFIX = "contact:"


def index_person(user_id: int, email: str, name: str | None = None, source: str = "unknown") -> None:
    display = (name or "").strip()
    if not email or "@" not in str(email) or not display:
        return
    try:
        ContactService().store(
            user_id,
            key=f"{_CONTACT_KEY_PREFIX}{email.strip().lower()}",
            value=display,
            source=source,
        )
    except Exception as exc:
        logger.debug("[contact_resolver] index_person failed for %s: %s", email, exc)


def index_contact_profile(user_id: int, profile: dict[str, object], source: str = "carddav") -> None:
    fn = (cast(str, profile.get("fn")) or "").strip()
    if not fn:
        return
    try:
        ContactService().store(
            user_id,
            key=f"{_CONTACT_KEY_PREFIX}{fn}",
            value=json.dumps(profile, ensure_ascii=False),
            source=source,
        )
    except Exception as exc:
        logger.debug("[contact_resolver] index_contact_profile failed for %s: %s", fn, exc)


def _parse_contact_row(key: str, raw_value: str) -> dict[str, object] | None:
    try:
        profile = json.loads(raw_value)
        if isinstance(profile, dict):
            return profile
    except (json.JSONDecodeError, TypeError, ValueError):
        pass
    suffix = key[len(_CONTACT_KEY_PREFIX):]
    return {"email": suffix, "name": raw_value}


def resolve(user_id: int, identifier: str, limit: int = 5) -> list[dict[str, object]]:
    if not identifier or not str(identifier).strip():
        return []
    try:
        rows = ContactRow.search(user_id, identifier.strip(), limit)
        contacts = []
        for r in rows:
            parsed = _parse_contact_row(r.key, r.value or "")
            if parsed is not None:
                contacts.append(parsed)
        return contacts
    except Exception as exc:
        logger.debug("[contact_resolver] resolve(%r) failed: %s", identifier, exc)
        return []
