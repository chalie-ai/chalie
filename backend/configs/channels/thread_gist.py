from __future__ import annotations

from typing import ClassVar

from configs.enums.channels import Channel
from configs.enums.policy_channel import PolicyChannel
from services.processor_config import ProcessorConfig


class ThreadGistConfig(ProcessorConfig):
    """Delegate channel for per-thread gist generation."""

    uses_delegate_provider: ClassVar[bool] = True
    thinking_mode: ClassVar[str] = "none"
    caches_prefix: ClassVar[bool] = False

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
        return """Name the subject matter of the conversation below — its opening message and the first reply — in a very terse 3-5 word topical label. Be direct and expressive but terse. Name the topic itself — do NOT use framing like "the user asked" or "the user wants" (e.g. "Mac Mini Research", "HN Post Feedback"). Your entire reply must be the label itself — no reasoning or thinking-out-loud, no preamble, no quotes, no markdown, no trailing punctuation."""
