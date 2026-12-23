from __future__ import annotations

import logging
import uuid
from collections.abc import Sequence
from typing import ClassVar, cast

from flask import g, request
from flask.typing import ResponseReturnValue

from api.endpoint import DocumentedResponse, Endpoint
from api.request import Request
from api.request.thread_settings import ThreadSend
from api.response.response import Response
from api.response.threads import ThreadSummary, ThreadBlock, TurnExecution, TurnSendResult, TurnStopResult
from api.thread_page import ThreadPage
from api.thread_scope import ThreadScope
from exceptions import EndpointError, NotFoundError
from models.thread import Thread
from models.transcript import Transcript
from services.thread_menu_service import ThreadMenuService
from services.turn_execution_service import TurnExecutionService
from services.turn_serializer_service import get_service as _serializer

logger = logging.getLogger(__name__)


class ThreadsEndpoint(Endpoint):
    """The thread resource: feed, per-turn block, send, and interrupt."""

    id_type: ClassVar[type[int] | type[str]] = int
    max_limit: ClassVar[int] = 120
    _post_may_create: ClassVar[bool] = False
    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"get_all", "get", "post", "delete"})
    request_dto: ClassVar[type[Request] | None] = ThreadSend
    request_multipart: ClassVar[bool] = True

    response_dto = {
        "get_all": DocumentedResponse(ThreadSummary, listing=True),
        "get": DocumentedResponse(ThreadBlock, extras=((404, "Thread not found"),)),
        "post": DocumentedResponse(
            TurnSendResult,
            extras=(
                (404, "Thread or project not found"),
                (422, "Empty message and no files, or an invalid form"),
                (500, "Failed to open turn execution"),
            ),
        ),
        "delete": DocumentedResponse(TurnStopResult, extras=((404, "Thread not found"),)),
    }

    _EXCLUDE_ROLES = ("subagent_return", "memory")

    _MAX_FILES = 10
    _MSG_REQUIRED = "message required"
    _FILE_PLACEHOLDER = "[File attached]"

    _PROJECT_UNCATEGORISED = "none"

    def get_all(self, page: int = 1, limit: int = 20) -> ResponseReturnValue:
        scope = ThreadScope.from_query()
        query = request.args.get("q", "")
        raw = request.args.get("archived")
        if raw not in (None, "0", "1"):
            raise EndpointError("archived must be 0 or 1")
        archived = None if raw is None else raw == "1"
        project = self._project_filter()
        user_id = cast(int, g.user_id)
        threads = Transcript.recent_threads(
            scope.channel,
            user_id=user_id,
            exclude_roles=self._EXCLUDE_ROLES,
            limit=limit,
            offset=(page - 1) * limit,
            query=query,
            archived=archived,
            project=project,
        )
        total = Transcript.count_turns(
            scope.channel, user_id=user_id, exclude_roles=self._EXCLUDE_ROLES, query=query,
            archived=archived, project=project,
        )
        return ThreadSummary.listing(
            self._summaries(threads, scope, user_id), page=page, limit=limit, total=total,
        )

    def get(self, id: int | str) -> ResponseReturnValue:
        channel, config_type = ThreadScope.turn_target()
        page = ThreadPage.from_query()
        user_id = cast(int, g.user_id)
        if Thread.owned(channel, cast("int", id), user_id) is None:
            raise NotFoundError("Thread not found")
        block = _serializer().serialize(
            channel, cast("int", id), config_type, page.limit, page.before, user_id=user_id,
        )
        return ThreadBlock.model_validate(block).single()

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        from controllers.message_processor import MessageProcessor  # noqa: PLC0415

        send = cast("ThreadSend", data)
        scope = ThreadScope.from_send(send.type)
        if not self.is_create(id) and Thread.owned(
            scope.channel, cast("int", id), cast(int, g.user_id)
        ) is None:
            raise NotFoundError("Thread not found")
        files = [f for f in send.files[:self._MAX_FILES] if f.filename]
        text = send.text.strip()
        if send.project_id is not None and not self.is_create(id):
            raise EndpointError("project_id is only for a new thread")
        ThreadMenuService.require_project(send.project_id, cast(int, g.user_id))
        if not text and not files:
            return Response.failure(self._MSG_REQUIRED), 422
        thread_id = max(cast("int", id), 0)
        placed = MessageProcessor.place_uploads(self._stage_uploads(cast("list[object]", files)))
        if not text:
            text = self._FILE_PLACEHOLDER

        mp = MessageProcessor.deliver(
            scope.config, text, role="user", thread_id=thread_id, files=placed, project_id=send.project_id,
            thinking_level=send.thinking_level,
        )
        if mp is None:
            return TurnSendResult(queued=True, thread_id=thread_id).single()
        if mp.execution is None:
            return Response.failure("Failed to open turn execution"), 500
        execution_row = mp.execution.to_dict()
        execution_row["thread_id"] = execution_row.pop("turn_id")
        execution = TurnExecution.model_validate(execution_row)
        return TurnSendResult(queued=False, thread_id=mp.turn_id, execution=execution).single()

    def delete(self, id: int | str) -> ResponseReturnValue:
        channel, _config_type = ThreadScope.turn_target()
        if Thread.owned(channel, cast("int", id), cast(int, g.user_id)) is None:
            raise NotFoundError("Thread not found")
        if TurnExecutionService.cancel_turn(channel, cast("int", id)) is None:
            return TurnStopResult(reason="no_active_turn").single()
        logger.info("[Threads API] cancel requested for turn %s channel=%s", id, channel)
        return TurnStopResult(cancelled=True).single()


    def _project_filter(self) -> int | str | None:
        raw = request.args.get("project")
        if raw is None:
            return None
        if raw == self._PROJECT_UNCATEGORISED:
            return Transcript.UNCATEGORISED
        try:
            return int(raw)
        except ValueError as exc:
            raise EndpointError("project must be none or a project id") from exc

    def _summaries(
        self, threads: list[dict[str, object]], scope: ThreadScope, user_id: int,
    ) -> list[ThreadSummary]:
        if not threads:
            return []

        turn_ids = [cast("int", t["turn_id"]) for t in threads if t.get("turn_id") is not None]
        gists = _serializer().bulk_gists(scope.channel, turn_ids)
        states = Thread.feed_states(scope.channel, turn_ids, user_id)
        summaries: list[ThreadSummary] = []
        for t in threads:
            turn_id = cast("int | None", t.get("turn_id"))
            state = states.get(turn_id) if turn_id is not None else None
            summaries.append(
                ThreadSummary(
                    thread_id=turn_id,
                    last_activity_at=cast("str | None", t.get("last_activity_at")),
                    preview=cast("str", t.get("preview") or ""),
                    row_count=cast("int", t["row_count"]),
                    gist=gists.get(turn_id) if turn_id is not None else None,
                    type=scope.type,
                    project_id=state.project_id if state is not None else None,
                    unread=state.unread if state is not None else False,
                    context_size=state.context_size if state is not None else None,
                )
            )
        return summaries

    def _stage_uploads(self, files: Sequence[object]) -> list[str]:
        from services.filename_utils import safe_filename  # noqa: PLC0415
        from services.tmp_storage import new_tmp_path  # noqa: PLC0415

        paths: list[str] = []
        for f in files:
            name = safe_filename(getattr(f, "filename")) or "attachment"
            tmp_path = new_tmp_path(f"{uuid.uuid4().hex[:8]}_{name}")
            getattr(f, "save")(tmp_path)
            paths.append(tmp_path)
        return paths
