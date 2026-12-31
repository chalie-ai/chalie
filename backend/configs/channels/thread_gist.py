from __future__ import annotations

from typing import ClassVar

from configs.enums.channels import Channel
from configs.enums.policy_channel import PolicyChannel
from configs.enums.provider_type import ProviderType
from services.llm_service import _strip_think_blocks
from services.processor_config import ProcessorConfig


class ThreadGistConfig(ProcessorConfig):
    """Delegate channel for per-thread gist generation."""

    provider_type: ClassVar[ProviderType] = ProviderType.DELEGATE
    thinking_mode: ClassVar[str] = "none"
    caches_prefix: ClassVar[bool] = False
    reply_is_result: ClassVar[bool] = True
    title_open: ClassVar[str] = "<title>"
    title_close: ClassVar[str] = "</title>"
    re_ask_limit: ClassVar[int] = 3
    prompt_close: ClassVar[str] = f"Put the label between {title_open} and {title_close}."

    def __init__(self, user_id: int) -> None:
        super().__init__(
            user_id=user_id,
            channel=Channel.DELEGATE_THREAD_GIST.value,
            role="thread_gist",
            policy_channel=PolicyChannel.SUBCONSCIOUS,
            always_available=[],
            skip_transcript=True,
            skip_input_row=True,
            suppress_history=True,
            memory_seed=False,
        )

    @property
    def system_prompt(self) -> str:
        return """Name the subject matter of the opening message below in a very terse 3-5 word topical label. Be direct and expressive but terse. Name the topic itself — do NOT use framing like "the user asked" or "the user wants" (e.g. "Mac Mini Research", "HN Post Feedback")."""

    @classmethod
    def title_in(cls, text: str) -> str:
        stripped, _ = _strip_think_blocks(text)
        end = stripped.rfind(cls.title_close)
        if end == -1:
            return ""
        start = stripped.rfind(cls.title_open, 0, end)
        if start == -1:
            return ""
        return stripped[start + len(cls.title_open):end].strip()

    def re_ask(self, text: str) -> str:
        if self.title_in(text):
            return ""
        return f"Reply again with the label between {self.title_open} and {self.title_close}."
