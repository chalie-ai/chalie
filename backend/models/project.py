# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from collections.abc import Sequence
from typing import ClassVar

from models.model import Model


class Project(Model):
    """One of the person's thread labels, named by its per-account unique ``name``."""

    __columns__: ClassVar[tuple[str, ...]] = ("id", "user_id", "name", "colour")

    @classmethod
    def get_table(cls) -> str:
        return "projects"

    COLOURS: ClassVar[tuple[str, ...]] = (
        "red", "orange", "amber", "green", "teal", "blue", "violet", "slate",
    )

    user_id: int
    name: str
    colour: str

    @classmethod
    def for_user(cls, user_id: int) -> Sequence[Project]:
        return cls.filter("user_id", user_id).order_by("name").get()

    @classmethod
    def owned(cls, project_id: int, user_id: int) -> Project | None:
        return cls.filter("id", project_id).filter("user_id", user_id).first()

    @classmethod
    def create(cls, name: str, colour: str, user_id: int) -> Project:
        return cls(user_id=user_id, name=name, colour=colour).save()