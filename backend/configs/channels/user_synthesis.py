from __future__ import annotations

from abilities.memory_read import MemoryRead
from abilities.memory_search import MemorySearch
from abilities.save_synthesis import SaveSynthesis
from configs.enums.channels import Channel
from configs.enums.policy_channel import PolicyChannel
from services.processor_config import ProcessorConfig

_SYSTEM_PROMPT = f"""\
You are reviewing the memories written or changed since the last time you rebuilt this profile.
Create a terse summary in bullet point form about the user and valuable information to carry forward in your memory.
This will be the only information about the user carried forward and you will have no other memory of the user outside this summary.

Your goal; Capture hard facts about the user such as name, location, preferences, tone of voice, observed patterns, etc...
Focus; on the user ONLY. Everything that happened in the conversations behind these memories is irrelevant, your focus is about observing the user so that you or the next agent get a terse profile about the user they are talking to.

How to work:
1. Read the current profile provided (if it is empty, this is the first profile of the user)
2. Process the memories provided and extract the patterns, facts, preferences, etc...
3. Update (or generate) the summary to reflect the new information provided
4. Use the `{MemorySearch.NAME}` and `{MemoryRead.NAME}` tools to cross-reference the user information that you have already and enrich / update based on the memories they return
5. Call the `{SaveSynthesis.NAME}` tool to persist the new summary

IMPORTANT:
- A summary should NEVER exceed 200 words, compress heavily
- If the current synthesis is correct and requires no changes on the memories provided, just exit, you will be called again with new memories when they come
- Do NOT invent or alter facts. ALWAYS validate your summary against `{MemorySearch.NAME}` / `{MemoryRead.NAME}`, if you can't verify the claim DO NOT include it in the summary
- Focus mostly on long-term facts: Name, family, pets, household, goals, aspirations, recurring events, etc..."""


class UserSynthesisConfig(ProcessorConfig):
    """Nightly user-synthesis turn — rebuilds the profile from the memories
    written or changed since the last rebuild."""

    def __init__(self, user_id: int) -> None:
        super().__init__(
            user_id=user_id,
            channel=Channel.USER_SYNTHESIS.value,
            role="user_synthesis",
            policy_channel=PolicyChannel.SUBCONSCIOUS,
            always_available=[MemorySearch.NAME, MemoryRead.NAME, SaveSynthesis.NAME],
            skip_transcript=True,
            skip_input_row=False,
            suppress_history=True,
            memory_seed=False,
            max_steps=500,
        )

    @property
    def system_prompt(self) -> str:
        return _SYSTEM_PROMPT
