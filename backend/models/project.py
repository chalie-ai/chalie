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
from services.background_turn import row_stamp
from services.time_utils import utc_now


class Project(Model):
    """One of the person's thread labels, named by its per-account unique ``name``."""

    __columns__: ClassVar[tuple[str, ...]] = (
        "id", "user_id", "name", "colour",
        "summary", "summary_through_id", "summary_pending_since",
    )

    @classmethod
    def get_table(cls) -> str:
        return "projects"

    COLOURS: ClassVar[tuple[str, ...]] = (
        "red", "orange", "amber", "green", "teal", "blue", "violet", "slate",
    )

    user_id: int
    name: str
    colour: str
    summary: str
    summary_through_id: int
    summary_pending_since: str | None

    @classmethod
    def for_user(cls, user_id: int) -> Sequence[Project]:
        return cls.filter("user_id", user_id).order_by("name").get()

    @classmethod
    def owned(cls, project_id: int, user_id: int) -> Project | None:
        return cls.filter("id", project_id).filter("user_id", user_id).first()

    @classmethod
    def name_and_summary(cls, project_id: int, user_id: int) -> tuple[str, str] | None:
        rows = cls.filter("id", project_id).filter("user_id", user_id).select("name", "summary")
        if not rows:
            return None
        return str(rows[0]["name"]), str(rows[0]["summary"])

    @classmethod
    def mark_summary_pending(cls, project_id: int, user_id: int) -> None:
        cls._bound_connection().execute(
            "UPDATE projects SET summary_pending_since = ? "
            "WHERE id = ? AND user_id = ? AND summary_pending_since IS NULL",
            (row_stamp(utc_now()), project_id, user_id),
        )

    @classmethod
    def due_for_summary(cls, older_than: str) -> Sequence[Project]:
        rows = cls._bound_connection().execute(
            "SELECT * FROM projects WHERE summary_pending_since IS NOT NULL "
            "AND datetime(summary_pending_since) <= datetime('now', ?)",
            (older_than,),
        ).fetchall()
        return [cls.hydrate(row) for row in rows]

    @classmethod
    def create(cls, name: str, colour: str, user_id: int) -> Project:
        return cls(user_id=user_id, name=name, colour=colour).save()