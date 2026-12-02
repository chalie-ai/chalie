# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""Feature test: the shared read-before-modify guard (``abilities/_read_guard.py``).

One rule for every ability that changes a file: the model's most recent ``read``
of the target must be newer than the most recent SUCCESSFUL change to that target
on this turn. No read at all and a read invalidated by the model's own earlier
edit both come back ``code=read-required``.

The guard only runs inside a turn, so its two bypasses — no processor at all,
and a processor whose turn never began — are asserted on the function directly.
"""

import sqlite3
from pathlib import Path

import pytest

from abilities._read_guard import read_guard
from configs.channels.user import UserConfig
from controllers.message_processor import MessageProcessor

pytestmark = pytest.mark.unit


def test_guard_bypasses_when_the_act_trail_cannot_be_inspected(
    db: sqlite3.Connection, tmp_path: Path,
) -> None:
    """A guard that cannot see the evidence must not invent a refusal.

    Neither bypass is reachable from a driven turn — the guard only runs inside
    one — so both are asserted on the function. The second uses a REAL processor
    that has not begun a turn: that is exactly the "no live turn" state, not a
    stand-in for it."""
    assert db is not None
    target = tmp_path / "notes.txt"
    target.write_text("alpha\nbeta\ngamma\n", encoding="utf-8")

    # No processor at all — e.g. an ability invoked outside the ACT loop.
    assert read_guard(None, target, refuse_partial=True) is None

    # A processor whose turn was never allocated: turn_id is the -1 sentinel
    # MessageProcessor.__init__ sets, and begin() would replace.
    inert = MessageProcessor(UserConfig(), raw_input="never begun")  # inert (I2)
    assert inert.turn_id == -1
    assert read_guard(inert, target, refuse_partial=True) is None
