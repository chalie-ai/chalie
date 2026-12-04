"""
Strata — a self-hosted OpenAI-protocol inference server.

MIT-licensed, and it serves one model at a time on its own address, which
defaults to ``http://127.0.0.1:8080/v1``.
https://github.com/Niko1221/Strata

Its ``/v1/models`` lists only the loaded model, and Strata's own
documentation names ``max_model_len`` as that model's context limit — the
figure the server is running with, in the server's own words. So that is the
single field read here.
https://github.com/Niko1221/Strata/blob/main/docs/DETAILS.md ("Metadata")

No key by default: Strata only validates a credential on servers started with
keys configured, so one is optional here rather than required.

Its reasoning scale is wider than OpenAI's and its ceiling is not a fixed
word, so it states one instead of inheriting. See STRATA_REASONING_EFFORTS.
"""

from __future__ import annotations

from typing import ClassVar

from configs.enums.thinking_level import ThinkingLevel
from services.llm_clients.openai_compatible import OpenAICompatibleClient
from services.llm_clients.thinking_map import STRATA_REASONING_EFFORTS


class StrataClient(OpenAICompatibleClient):
    PLATFORM: ClassVar[str] = 'strata'
    LABEL: ClassVar[str] = 'Strata (self-hosted)'
    DEFAULT_BASE_URL: ClassVar[str] = 'http://localhost:8080/v1'
    REQUIRES_KEY: ClassVar[bool] = False

    WINDOW_FIELDS: ClassVar[tuple[str, ...]] = ('max_model_len',)

    REASONING_EFFORTS: ClassVar[dict[ThinkingLevel, str]] = STRATA_REASONING_EFFORTS
