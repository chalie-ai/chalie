from typing import cast

import pytest
from tests._tool_result_harness import built

pytestmark = pytest.mark.unit


def test_email_calendar_contacts_are_registered() -> None:
    from abilities._registry import AbilityRegistry
    from abilities._ability import Ability

    for name in ("email", "calendar", "contacts"):
        ability = AbilityRegistry.get(name)
        assert isinstance(ability, Ability), f"{name} is not an Ability subclass"
        assert ability.NAME == name
        assert isinstance(ability.get_summary(), str) and ability.get_summary()
        assert isinstance(ability.get_parameters(), dict)
        assert 6 <= len(ability.get_examples()) <= 8, (
            f"{name}.get_examples() has {len(ability.get_examples())} entries, expected 6–8"
        )


def test_email_not_connected_returns_structured_error() -> None:
    from abilities.email import EmailAbility
    from contracts.params.capability_params_bag import CapabilityParamsBag

    result = EmailAbility().run(built(CapabilityParamsBag.from_params({"action": "search"})))
    assert result.status == "error"
    assert result.code == "not-connected"
    assert "not connected" in cast(str, result.body).lower()
    assert "mail integration" in (result.hint or "").lower()


def test_calendar_write_not_connected_returns_tool_result_error() -> None:
    from abilities.calendar import CalendarAbility
    from contracts.params.capability_params_bag import CapabilityParamsBag

    result = CalendarAbility().run(
        built(CapabilityParamsBag.from_params(
            {"action": "update_event", "uid": "test-123", "summary": "New title"}
        ))
    )
    assert result.status == "error"
    assert result.code == "not-connected"
    assert "not connected" in cast(str, result.body).lower()
    assert "mail integration" in (result.hint or "").lower()


def test_contacts_not_connected_returns_structured_error() -> None:
    from abilities.contacts import ContactsAbility
    from contracts.params.contacts_params_bag import ContactsParamsBag

    result = ContactsAbility().run(built(ContactsParamsBag.from_params({"action": "list"})))
    assert result.status == "error"
    assert result.code == "not-connected"
    assert "not connected" in cast(str, result.body).lower()
    assert "mail integration" in (result.hint or "").lower()
