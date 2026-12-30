from __future__ import annotations

from typing import cast

from flask import g, request

from configs.channels import ProcessorConfig, config_for
from configs.enums.channels import delegate_type
from exceptions import EndpointError


class ThreadScope:
    """One request's resolved thread scope: the config type, its ProcessorConfig
    and the transcript channel that config reads and writes."""

    DEFAULT = "user"

    def __init__(self, config_type: str, user_id: int) -> None:
        try:
            self.config: ProcessorConfig = config_for(config_type, user_id)
        except ValueError as exc:
            raise EndpointError("Invalid type") from exc
        self.type = config_type
        self.channel: str = self.config.channel

    @classmethod
    def from_query(cls) -> ThreadScope:
        if "channel" in request.args:
            raise EndpointError("Only a single-turn read or stop is addressed by channel")
        return cls(request.args.get("type") or cls.DEFAULT, cast("int", g.user_id))

    @classmethod
    def from_send(cls, config_type: str) -> ThreadScope:
        if "channel" in request.args:
            raise EndpointError("A send is addressed by type, not channel")
        return cls(config_type or cls.DEFAULT, cast("int", g.user_id))

    @classmethod
    def turn_target(cls) -> tuple[str, str | None]:
        if "channel" not in request.args:
            scope = cls.from_query()
            return scope.channel, scope.type
        if "type" in request.args:
            raise EndpointError("Pass type or channel, not both")
        channel = request.args["channel"]
        if delegate_type(channel) is None:
            raise EndpointError("Invalid channel")
        return channel, None
