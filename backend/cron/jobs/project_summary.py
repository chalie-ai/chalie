from __future__ import annotations

import logging
from collections.abc import Sequence
from typing import cast

from configs.channels.project_summary import ProjectSummaryConfig
from cron.base import ScheduledJob, llm_provider_configured
from exceptions import ContextLimit
from models.project import Project
from models.thread import Thread
from models.transcript import Transcript
from services.background_turn import BackgroundThread, row_stamp
from services.database import Database
from services.llm_service import _strip_think_blocks
from services.local_settings_service import LocalSettingsService
from services.time_utils import utc_now

_LOG = "[PROJECT SUMMARY]"
_SOURCE = "project_summary_job"
_SUMMARY_GAP = "-1 hour"
_HEADERS = ("## Overview", "## To Do", "## In Progress", "## Completed")

logger = logging.getLogger(__name__)


def _render_window(rows: Sequence[Transcript]) -> str:
    parts: list[str] = []
    current: int | None = None
    for row in rows:
        if row.thread_id != current:
            current = row.thread_id
            thread = Thread.get(current) if current is not None else None
            parts.append(f"### Thread: {(thread.summary if thread is not None else None) or 'Untitled'}")
        speaker = "User" if row.role == "user" else "Chalie"
        parts.append(f"{speaker}: {row.content}")
        parts.append("")
    return "\n".join(parts)


def _has_headers(text: str) -> bool:
    return all(header in text for header in _HEADERS)


class ProjectSummaryJob(ScheduledJob):
    """Minute-aligned cron job refreshing the summary of each project with pending activity."""

    name = "project_summary"
    switch = LocalSettingsService.PROJECT_SUMMARY

    def should_run(self) -> bool:
        """Invoked by cron.runner._poll_and_dispatch on each minute poll."""
        return super().should_run() and llm_provider_configured()

    def _run(self) -> str:
        """Invoked by ScheduledJob.execute once the cron gate passes."""
        candidates = Project.due_for_summary(_SUMMARY_GAP)
        updated = failed = 0
        for project in candidates:
            project_id = cast(int, project.id)
            try:
                ok = self._refresh(project, project_id)
            except Exception:  # noqa: BLE001
                logger.exception("[CRON] %s: project %s failed to summarise", self.name, project_id)
                ok = False
            if ok:
                updated += 1
            else:
                Project.filter("id", project_id).update(summary_pending_since=row_stamp(utc_now()))
                failed += 1
        return f"candidates={len(candidates)} updated={updated} failed={failed}"

    def _refresh(self, project: Project, project_id: int) -> bool:
        rows = Transcript.project_summary_rows(project_id, project.summary_through_id)
        if not rows:
            self._store(project_id, project.summary_through_id)
            return True
        turn = BackgroundThread(
            lambda: ProjectSummaryConfig(project.user_id, project.name, project.summary),
            _LOG, _SOURCE,
        )
        window = rows
        while True:
            mp = turn.run(_render_window(window))
            if isinstance(mp.crash_exception, ContextLimit):
                if len(window) == 1:
                    logger.error(
                        "%s project %s is over the context window on its own — keeping the old summary",
                        _LOG, project_id,
                    )
                    return False
                window = window[len(window) // 2:]
                continue
            if not turn.completed(mp, "summary turn"):
                return False
            summary = _strip_think_blocks(mp.result())[0]
            if not _has_headers(summary):
                logger.error(
                    "%s project %s reply is missing the summary headers — keeping the old summary",
                    _LOG, project_id,
                )
                return False
            self._store(project_id, cast(int, rows[-1].id), summary)
            return True

    def _store(self, project_id: int, through_id: int, summary: str | None = None) -> None:
        with Database.transaction():
            fields: dict[str, object] = {}
            if summary is not None:
                fields.update(summary=summary, summary_through_id=through_id)
            newer = Transcript.project_summary_rows(project_id, through_id)
            fields["summary_pending_since"] = row_stamp(utc_now()) if newer else None
            Project.filter("id", project_id).update(**fields)