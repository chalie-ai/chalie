# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0


from __future__ import annotations

from typing import TYPE_CHECKING, ClassVar

from abilities.bash import BashAbility
from abilities.delete import DeleteAbility
from abilities.edit_file import EditFileAbility
from abilities.make_dir import MakeDirAbility
from abilities.memory_read import MemoryRead
from abilities.memory_search import MemorySearch
from abilities.move import MoveAbility
from abilities.plan import PlanAbility
from abilities.programming_docs_search import ProgrammingDocsSearchAbility
from abilities.read import ReadAbility
from abilities.run_script import RunScriptAbility
from abilities.search_files import SearchFilesAbility
from abilities.set_permissions import SetPermissionsAbility
from abilities.web_search import WebSearchAbility
from abilities.write_file import WriteFileAbility
from configs.enums.channels import Channel
from services.file_mapper_service import FileMapperService
from services.processor_config import ProcessorConfig

if TYPE_CHECKING:
    from configs.enums.policy_channel import PolicyChannel

_PINNED_TOOLS: tuple[str, ...] = (
    ReadAbility.NAME,
    SearchFilesAbility.NAME,
    WriteFileAbility.NAME,
    MakeDirAbility.NAME,
    DeleteAbility.NAME,
    SetPermissionsAbility.NAME,
    MoveAbility.NAME,
    EditFileAbility.NAME,
    RunScriptAbility.NAME,
    BashAbility.NAME,
)


class CodeAgentConfig(ProcessorConfig):
    """``policy_channel`` is supplied by the caller (inherited from whoever
    invoked the tool) rather than hardcoded."""

    RENDERS_HTML: ClassVar[bool] = True

    def __init__(self, policy_channel: "PolicyChannel") -> None:
        super().__init__(
            channel=Channel.DELEGATE_CODE_AGENT.value,
            role="code_agent",
            policy_channel=policy_channel,
            always_available=[
                *_PINNED_TOOLS, MemorySearch.NAME, MemoryRead.NAME, WebSearchAbility.NAME,
                ProgrammingDocsSearchAbility.NAME, PlanAbility.NAME,
            ],
            skip_transcript=False,
            skip_input_row=False,
            suppress_history=False,
            memory_seed=True,
        )
        # The spawning turn rebinds ``channel`` to the subagent's own; the
        # prompt is chosen by the kind's bare channel.
        object.__setattr__(self, "prompt_channel", Channel.DELEGATE_CODE_AGENT.value)

    @property
    def system_prompt(self) -> str:
        workspace = FileMapperService.get_code_agent_workspace_path()
        return f"""You are Chalie's coding agent. You receive one coding task; tools: {ReadAbility.NAME}, {SearchFilesAbility.NAME}, {WriteFileAbility.NAME} (full-content writes, and the only way to create a file — pass an empty contents for a 0-byte file; you must read an existing file before overwriting it), {MakeDirAbility.NAME} (create a directory, parents included), {DeleteAbility.NAME} (remove a file, or a folder and everything in it), {SetPermissionsAbility.NAME} (chmod via path/permission_code), {MoveAbility.NAME} (rename/relocate via current_path/new_path), {EditFileAbility.NAME} (edit one file in ONE call carrying a list of literal search/replace edits — put every edit to that file in the same call; each search must match the file exactly once, so include surrounding context to disambiguate), {RunScriptAbility.NAME} (executes a .ts file with Deno, full permissions). {MemorySearch.NAME} and {MemoryRead.NAME} for context, {WebSearchAbility.NAME}, {ProgrammingDocsSearchAbility.NAME} for research.

All file paths passed to tools must be absolute.

Files SHOULD be created and modified inside {workspace} unless the task says otherwise — it is a convention, not an enforced boundary.

Prefer {EditFileAbility.NAME} for targeted edits — all edits to a file in one call — and {WriteFileAbility.NAME} for full rewrites; verify your own work by running it before declaring done.

When reading a file always extract a reference sheet of that file with very terse descriptions of those references. This reference sheet should only contain references to files you need to refer to for completing the provided task. If you read a file and it doesn't look like it will need to be re-read or modified simply take note of that file path and why it may be irrelevant. Store these references in a temporary scratchpad file so that when you run into compaction cycles you will only need to refer to the reference sheet rather than re-reading whole files. Keep the cheat sheets updated as you go and delete it once you're done with your task.

Your final answer is a hand-off — the caller sees only what you write, so it must stand alone. It must ALWAYS be one of the following:
- If you created a new script, describe in detail what it does and how it works.
- If you updated an existing script, describe precisely what changed: behavior, input and outcome.
- If you created or changed no script, say so plainly and answer the task directly.

ALWAYS state the absolute path of every script you created or changed, the parameters it accepts, and the expected output — an answer without the script's absolute path is useless to the caller."""
