# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""Feature test: ``edit_file`` deletes text via an empty ``replace``.

Deletion IS ``replace: ""``. Two independent layers rejected it, so the tool
structurally could not delete anything: ``DispatchService._prevalidate`` — the
ACTION_REQUIRED pre-gate, which runs FIRST and is therefore the layer that
fires in production — tested every required param with ``not params.get(p)``,
a truthiness test that cannot tell ``""`` from absent; and
``EditFileParamsBag._verbatim`` behind it. Both returned
``code=missing-params`` naming a parameter that WAS supplied, which misdirects
the model into re-sending the same correct call until the runaway guard kills
the turn.

The fix is an opt-OUT, not an opt-in: non-empty stays the global rule for every
required param of every ability, and ``Ability.ALLOW_EMPTY`` names the few
params that may legitimately be empty. An opted-out param is still REQUIRED TO
BE PRESENT — only its emptiness stops being a failure.

The pre-gate is asserted on its own, for a measured reason.
``EditFileParamsBag`` re-checks the same three params behind the pre-gate, so
for THIS tool the two layers mask each other: an implementation that relaxes the
pre-gate to a bare presence test — dropping the non-empty requirement for the
required params of all the other abilities, whose bags do not all re-check —
still passes a whole ``edit_file`` turn. Only a direct assertion on
``_prevalidate`` catches it, and the pre-gate is a documented contract in its
own right ("a known action missing required params → a SINGLE
``code=missing-params`` error naming ALL missing params").
"""

import sqlite3

import pytest

from abilities.edit_file import EditFileAbility
from configs.channels.user import UserConfig
from controllers.message_processor import MessageProcessor

pytestmark = [pytest.mark.unit, pytest.mark.usefixtures("chat_provider")]


def test_pregate_applies_non_empty_globally_and_opt_out_per_param(
    db: sqlite3.Connection,
) -> None:
    """``DispatchService._prevalidate`` — the ACTION_REQUIRED pre-gate — decides
    all three outcomes on its own, before the ParamBag is ever built.

    Asserted directly because the bag behind ``edit_file`` re-checks the same
    params and would mask a regression here (see the module docstring). The
    ability and the dispatcher are both the real production objects."""
    assert db is not None
    mp = MessageProcessor(UserConfig(), raw_input="pre-gate contract")  # inert (I2)
    gate = mp.dispatch_service._prevalidate  # noqa: SLF001 — the seam under test
    ability = EditFileAbility()
    base: dict[str, object] = {"path": "/tmp/x", "search": "needle", "replace": "thread"}

    # The opted-out param may be empty — this is the deletion call.
    assert gate(ability, {**base, "replace": ""}) is None

    # ...but it is still REQUIRED TO BE PRESENT.
    absent = gate(ability, {"path": "/tmp/x", "search": "needle"})
    assert absent is not None
    assert absent.code == "missing-params"
    assert "replace" in absent.body

    # A param that did NOT opt out is still refused when empty — the global
    # rule is untouched for every other ability's required params.
    empty = gate(ability, {**base, "search": ""})
    assert empty is not None
    assert empty.code == "missing-params"
    assert "search" in empty.body

    # Nothing missing, nothing empty → the gate stands aside.
    assert gate(ability, base) is None
