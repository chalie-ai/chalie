"""Inbound DTO for the settings/personality action.

The wire key is ``tuple`` (what the frontend sends); the Python field name is
``tuple_`` to avoid shadowing the builtin, mirroring the legacy DTO this
action replaces. ``StrictInt`` rejects ``bool`` — the old hand-rolled
``isinstance(v, int) and not isinstance(v, bool)`` check is now enforced
structurally by the element type.
"""

from __future__ import annotations

from typing import Annotated, Literal

from pydantic import ConfigDict, Field, StrictInt

from .request import Request


class PersonalityRequest(Request):
    """Request shape: exactly five ints, each in the [-2, 2] slider range."""

    model_config = ConfigDict(populate_by_name=True, serialize_by_alias=True)

    tuple_: list[Annotated[StrictInt, Field(ge=-2, le=2)]] = Field(
        alias="tuple", min_length=5, max_length=5
    )


class AutoArchiveChange(Request):
    """Body for POST /api/settings/auto-archive — how long a thread stays idle
    before Chalie archives it.

    The window is one of the Brain's choices, so the field is a ``Literal`` and
    anything else — 2 days, ``"7 days"``, ``0`` — is refused at the boundary
    with a 422 rather than reaching the sweep. ``None`` switches the sweep off,
    which removes the setting row entirely: there is no stored value meaning
    off."""

    days: Literal[1, 3, 5, 7, 14, 30, 90] | None
