# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""Feature test: ``Ability.VERBATIM`` params reach ``run()`` byte for byte.

The dispatch seam scrubs every argument value — leaked provider sentinel tokens
out, surrounding whitespace trimmed (``ProviderService.sanitize_args``). That is
right for a value the tool INTERPRETS (a path, a query, a city) and wrong for one
it STORES. ``edit_file``'s ``search`` is an anchor that must match the file
character for character, and its ``replace`` is written into the file as-is; a
trim there is a silent rewrite of the user's file.

Measured before the fix, not inferred: ``edit_file(search="DELETE THIS LINE\\n",
replace="")`` deleted only ``"DELETE THIS LINE"`` and left a blank line behind,
because the trailing newline never reached the ability. The same trim made
indentation edits, whole-file clears, and whitespace-only replacements
impossible, and it silently dropped the trailing newline from every file
``write_file`` has ever written.

The fix is an opt-OUT: scrubbing stays the global rule and an ability names the
few params that must arrive untouched. The seam itself is asserted, because a
bag sitting behind the seam has already masked one regression on this exact
path (see ``test_edit_file_empty_replace.py``).
"""

import sqlite3

import pytest

from configs.channels.user import UserConfig
from controllers.message_processor import MessageProcessor

pytestmark = [pytest.mark.unit, pytest.mark.usefixtures("chat_provider")]


def test_seam_scrubs_every_value_except_the_verbatim_params(
    db: sqlite3.Connection,
) -> None:
    """``DispatchService._prepare`` decides this on its own, before any ParamBag
    is built.

    Asserted directly because the bags behind these tools re-validate the same
    params and have already masked one regression on this path. The dispatcher
    and the abilities are the real production objects."""
    assert db is not None
    mp = MessageProcessor(UserConfig(), raw_input="verbatim seam contract")  # inert (I2)
    prepare = mp.dispatch_service._prepare  # noqa: SLF001 — the seam under test

    params, _summary, ability = prepare("edit_file", {
        "path": "  /tmp/x  ",
        "search": "\n\tanchor \n",
        "replace": "    padded    ",
    })
    assert ability is not None
    assert params["path"] == "/tmp/x"                 # interpreted → scrubbed
    assert params["search"] == "\n\tanchor \n"        # stored → untouched
    assert params["replace"] == "    padded    "      # a whitespace-only edit is real

    # An ability that declared no VERBATIM params is unaffected: the global rule
    # still applies to every one of its values.
    plain, _plain_summary, plain_ability = prepare("read", {"source": "  /tmp/x  "})
    assert plain_ability is not None
    assert plain["source"] == "/tmp/x"

    # Keys are healed BEFORE values are scrubbed, so the exemption — declared in
    # canonical names — still holds when the model reached the param through a
    # variant key.
    healed, _healed_summary, _healed_ability = prepare("edit_file", {
        "path": "/tmp/x", "search": "anchor", "Replace": "  padded  ",
    })
    assert healed["replace"] == "  padded  "

    # The exemption is total, sentinel stripping included: a leaked token written
    # into a file is visible and recoverable, whereas one silently deleted from an
    # anchor turns into an unexplainable not-found.
    sentinel, _sentinel_summary, _sentinel_ability = prepare("edit_file", {
        "path": "/tmp/x", "search": "a<|end|>b", "replace": "c",
    })
    assert sentinel["search"] == "a<|end|>b"

    # act_summary is a framework field, lifted out before healing and scrubbed on
    # its own — no ability declares it, so it must never be routed by VERBATIM.
    _lifted, summary, _lifted_ability = prepare("edit_file", {
        "path": "/tmp/x", "search": "a", "replace": "b", "act_summary": "  narrating  ",
    })
    assert summary == "narrating"
    assert "act_summary" not in _lifted
