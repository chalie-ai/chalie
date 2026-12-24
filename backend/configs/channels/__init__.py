# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from configs.channels._common import DEFAULT_ALWAYS_AVAILABLE
from configs.channels.browser_agent import BrowserAgentConfig
from configs.channels.external_agent import EAMPConfig
from configs.channels.scheduled import ScheduledConfig
from configs.channels.subtask_agent import (
    ExternalAgentSubtaskAgentConfig,
    ScheduledSubtaskAgentConfig,
    UserSubtaskAgentConfig,
)
from configs.channels.project_summary import ProjectSummaryConfig
from configs.channels.thread_gist import ThreadGistConfig
from configs.channels.user import UserConfig
from configs.channels.user_synthesis import UserSynthesisConfig
from configs.channels.video import VideoConfig
from configs.channels.vision import VisionConfig
from configs.channels.web_agent import WebAgentConfig
from configs.enums.config_type import ConfigTypeEnum
from services.processor_config import ProcessorConfig


def config_for(config_type: "ConfigTypeEnum | str", user_id: int) -> ProcessorConfig:
    if config_type == ConfigTypeEnum.USER:
        return UserConfig(user_id)
    if config_type == ConfigTypeEnum.SCHEDULED:
        return ScheduledConfig(user_id)
    raise ValueError("Invalid type provided")


__all__ = [
    "BrowserAgentConfig",
    "DEFAULT_ALWAYS_AVAILABLE",
    "EAMPConfig",
    "ExternalAgentSubtaskAgentConfig",
    "ProcessorConfig",
    "ProjectSummaryConfig",
    "ScheduledConfig",
    "ScheduledSubtaskAgentConfig",
    "ThreadGistConfig",
    "UserConfig",
    "UserSubtaskAgentConfig",
    "UserSynthesisConfig",
    "VideoConfig",
    "VisionConfig",
    "WebAgentConfig",
    "config_for",
]
