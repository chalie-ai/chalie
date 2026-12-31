# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

from typing import ClassVar

from configs.channels.vision import VisionConfig
from configs.enums.provider_type import ProviderType


class VideoConfig(VisionConfig):
    """Single-shot, no-tools video description via the video provider."""

    provider_type: ClassVar[ProviderType] = ProviderType.VIDEO

    @property
    def system_prompt(self) -> str:
        return """If the user input contains questions or remarks, answer them directly; otherwise return a detailed description of what you see in the video. Be rich in detail — people, vehicles, animals, resemblances, colours, shapes, and any visible text."""
