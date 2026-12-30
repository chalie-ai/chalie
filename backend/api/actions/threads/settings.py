from __future__ import annotations

from typing import ClassVar, cast

from flask import g
from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from api.request import Request
from api.request.thread_settings import ThreadSettingsChange
from api.response.threads import ThreadSettings
from api.thread_scope import ThreadScope
from exceptions import EndpointError, NotFoundError
from models.thread import Thread
from services.account_provider_service import AccountProviderService
from services.provider_cache_service import ProviderCacheService


class ThreadsSettings(Action):
    """Reads and changes the model and thinking level a thread runs on."""

    id_type: ClassVar[type[int] | type[str]] = int
    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"get", "post"})
    request_dto: ClassVar[type[Request] | None] = ThreadSettingsChange
    response_dto = {
        "get": DocumentedResponse(ThreadSettings),
        "post": DocumentedResponse(
            ThreadSettings,
            extras=(
                (400, "This account may not use that provider"),
                (404, "Thread not found"),
            ),
        ),
    }

    def get(self, id: int | str) -> ResponseReturnValue:
        channel = ThreadScope.from_query().channel
        turn_id = cast("int", id)
        user_id = cast(int, g.user_id)
        if self.is_create(turn_id):
            return self._body(user_id, self._latest(channel, user_id))
        thread = Thread.owned(channel, turn_id, user_id)
        if thread is None:
            raise NotFoundError("Thread not found")
        return self._body(user_id, thread)

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        channel = ThreadScope.from_query().channel
        change = cast("ThreadSettingsChange", data)
        turn_id = cast("int", id)
        user_id = cast(int, g.user_id)
        thread: Thread | None = None
        if self.is_create(turn_id):
            thread = self._latest(channel, user_id)
            if thread is None:
                raise NotFoundError("Thread not found")
            turn_id = thread.turn_id
        elif Thread.owned(channel, turn_id, user_id) is None:
            raise NotFoundError("Thread not found")
        if change.provider_id not in AccountProviderService().allowed_provider_ids(user_id):
            raise EndpointError("This account may not use that provider")
        if not Thread.set_settings(channel, turn_id, change.provider_id, change.thinking_level):
            raise NotFoundError("Thread not found")
        return self._body(user_id, Thread.owned(channel, turn_id, user_id))

    @staticmethod
    def _latest(channel: str, user_id: int) -> Thread | None:
        return Thread.filter("channel", channel).filter("user_id", user_id).order_by("turn_id DESC").first()

    @staticmethod
    def _body(user_id: int, thread: Thread | None) -> ResponseReturnValue:
        provider = ProviderCacheService.chat_provider(user_id, thread.provider_id if thread else None)
        return ThreadSettings(
            provider_id=cast("int | None", provider.get("id")),
            thinking_level=thread.thinking_level if thread else "medium",
            thread_id=thread.turn_id if thread else None,
        ).single()
