# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from enum import Enum


_DELEGATE_PREFIX = "delegate:"

DELEGATE_CHANNEL_SPAN: tuple[str, str] = (
    _DELEGATE_PREFIX,
    _DELEGATE_PREFIX[:-1] + chr(ord(_DELEGATE_PREFIX[-1]) + 1),
)


class Channel(str, Enum):
    """The transcript/telemetry channel strings scoping a conversation."""

    USER          = "user"
    SCHEDULE      = "schedule"
    MEMORY_HYGIENE    = "memory_hygiene"
    MEMORY_CONVERSION = "memory_conversion"
    USER_SYNTHESIS    = "user_synthesis"
    COMPACTION      = "compaction"
    SKILL_KEYWORDS    = "skill_keywords"
    SKILL_DESCRIPTION = "skill_description"
    DELEGATE_PIM_AGENT     = "delegate:pim_agent"
    DELEGATE_THREAD_GIST = "delegate:thread_gist"
    DELEGATE_BROWSER_AGENT = "delegate:browser_agent"
    DELEGATE_WEB_AGENT   = "delegate:web_agent"
    DELEGATE_VISION      = "delegate:vision"
    DELEGATE_CODE_AGENT  = "delegate:code_agent"
    DELEGATE_ARTIFACT_AGENT = "delegate:artifact_agent"
    DELEGATE_SUBTASK_AGENT  = "delegate:subtask_agent"
    DELEGATE_PROJECT_SUMMARY = "delegate:project_summary"
    DELEGATE_GOAL_CRITIC = "delegate:goal_critic"
    EXTERNAL_AGENT = "external-agent"

    @classmethod
    def for_external_agent(cls, name: str) -> str:
        return f"{cls.EXTERNAL_AGENT.value}:{name}"

    @classmethod
    def for_agent(cls, name: str, agent_id: int) -> str:
        return f"{_DELEGATE_PREFIX}{name}:{agent_id}"


WATCHABLE_DELEGATE_CHANNELS: frozenset[str] = frozenset({
    Channel.DELEGATE_WEB_AGENT.value,
    Channel.DELEGATE_BROWSER_AGENT.value,
    Channel.DELEGATE_PIM_AGENT.value,
    Channel.DELEGATE_CODE_AGENT.value,
    Channel.DELEGATE_ARTIFACT_AGENT.value,
    Channel.DELEGATE_SUBTASK_AGENT.value,
})


def delegate_agent_id(channel: str) -> int | None:
    base, _, tail = channel.rpartition(":")
    if base not in WATCHABLE_DELEGATE_CHANNELS or not (tail.isascii() and tail.isdigit()) or str(int(tail)) != tail:
        return None
    return int(tail)


def delegate_type(channel: str) -> str | None:
    if delegate_agent_id(channel) is not None:
        channel = channel.rpartition(":")[0]
    if channel not in WATCHABLE_DELEGATE_CHANNELS:
        return None
    return channel.removeprefix(_DELEGATE_PREFIX)
