# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

"""Project — one ``projects`` row: a label the person files threads under.

Active-record row-model. INTEGER-autoincrement PK, so the base
``Model.save()``/``delete()`` apply unchanged. A project exists for the person
only: its name and colour reach the thread list, never a prompt. ``name`` is
unique, ``colour`` is one of :attr:`COLOURS` — a preset key the front end
paints a swatch from, never a CSS value. A thread carrying no ``project_id``
is uncategorised. Holds no mp, calls no service (Rule-3 depth).
"""

from __future__ import annotations

from typing import ClassVar

from models.model import Model


class Project(Model):
    """One of the person's thread labels, named by its unique ``name``."""

    __columns__: ClassVar[tuple[str, ...]] = ("id", "name", "colour")

    @classmethod
    def get_table(cls) -> str:
        return "projects"

    #: The ``colour`` vocabulary — the whole set a project may carry.
    COLOURS: ClassVar[tuple[str, ...]] = (
        "red", "orange", "amber", "green", "teal", "blue", "violet", "slate",
    )

    name: str
    colour: str
