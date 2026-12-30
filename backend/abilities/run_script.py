# Copyright 2026 Chalie AI
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import logging
import shutil
import subprocess
import time
from pathlib import Path
from typing import ClassVar

from abilities._ability import Ability
from abilities._result import ToolResult
from abilities.write_file import WriteFileAbility
from configs.enums.ability_category import AbilityCategory
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from contracts.params.run_script_params_bag import RunScriptParamsBag

logger = logging.getLogger(__name__)

_DENO_BIN = "deno"

_EXEC_TIMEOUT_S = 600

_DENO_RUN_FLAGS: tuple[str, ...] = ("run", "--no-config", "-A")


class RunScriptAbility(Ability[RunScriptParamsBag]):
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.SYSTEM

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {"": (Keys.path,)}

    PARAMS: ClassVar[type[ParamBag] | None] = RunScriptParamsBag
    NAME: ClassVar[str] = "run_script"

    def get_summary(self) -> str:
        from abilities.code_agent import CodeAgentAbility  # noqa: PLC0415

        return (
            "Run an existing TypeScript (.ts) file with Deno, with full "
            "permissions (file, network, env, and every other capability). "
            f"Scripts conventionally live in the {CodeAgentAbility.NAME} workspace (the "
            "default place the coding agent writes them), but any absolute "
            f".ts path can be executed. Write the script with {WriteFileAbility.NAME} "
            "first, then run it here. Optional args are passed to the "
            "script and readable inside it as Deno.args."
        )

    def get_examples(self) -> list[str]:
        return [
            "run the script.ts file I just wrote",
            "execute main.ts and show me the output",
            "run the data processing script",
            "test the function by running test.ts",
            "run the file that fetches and parses the API response",
            "execute the script that writes the report to disk",
            "run this TypeScript file to verify it works",
            "run the script and tell me if it errors",
        ]

    def get_search_tooltip(self) -> str:
        return "run a TypeScript file with Deno"

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.path: {
                "type": "string",
                "description": (
                    "Absolute path to the .ts file to run. The file must "
                    f"already exist — create it first with {WriteFileAbility.NAME}."
                ),
            },
            Keys.args: {
                "type": "array",
                "items": {"type": "string"},
                "description": (
                    "Optional command-line arguments passed to the script, "
                    "readable inside it as Deno.args."
                ),
            },
        },
        "required": [Keys.path],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    _ERR_NOT_TS = "Only .ts files can be run."
    _ERR_TIMEOUT = (
        "Your script was stopped because it ran longer than 10 minutes. "
        "This usually means an infinite loop or an operation that is too "
        "large — check your loop conditions or reduce the amount of work."
    )
    _ERR_NO_DENO = "The TypeScript runtime (Deno) is not installed, so the script could not be run."
    _ERR_CRASHED = "The script could not be run: the Deno process exited unexpectedly without returning a result."

    def run(self, params: RunScriptParamsBag) -> ToolResult:
        script_path = Path(params.path)

        if not script_path.is_absolute():
            return ToolResult.err(
                "The script path must be an absolute path.",
                code="invalid-path",
                hint="Pass an absolute path like /path/to/script.ts.",
            )

        if not script_path.exists():
            return ToolResult.err(
                f"{params.path} does not exist.",
                code="not-found",
                hint=f"use {WriteFileAbility.NAME} to create the script first.",
            )

        if script_path.suffix != ".ts":
            return ToolResult.err(
                self._ERR_NOT_TS,
                code="unsupported-file-type",
                hint="only TypeScript (.ts) files can be run.",
            )

        return self._execute_with_cap(script_path, params.args)

    def _execute_with_cap(self, script_path: Path, script_args: list[str]) -> ToolResult:
        if shutil.which(_DENO_BIN) is None:
            return ToolResult.err(
                self._ERR_NO_DENO,
                code="no-runtime",
                hint="install Deno so scripts can be run.",
            )

        started = time.monotonic()
        try:
            completed = subprocess.run(  # noqa: S603
                [_DENO_BIN, *_DENO_RUN_FLAGS, str(script_path), *script_args],
                capture_output=True,
                text=True,
                timeout=_EXEC_TIMEOUT_S,
            )
        except subprocess.TimeoutExpired:
            return ToolResult.err(
                self._ERR_TIMEOUT,
                code="timeout",
                hint="reduce the amount of work or run on a smaller input.",
            )
        except OSError:
            return ToolResult.err(
                self._ERR_CRASHED,
                code="deno-crashed",
                hint="retry, or simplify the script so it runs cleanly.",
            )

        duration_ms = int((time.monotonic() - started) * 1000)
        return self._assemble(completed.stdout, completed.stderr, completed.returncode, duration_ms)

    def _assemble(self, stdout: str, stderr: str, exit_code: int, duration_ms: int) -> ToolResult:
        return ToolResult.ok(
            {
                "stdout": stdout,
                "stderr": stderr,
                "exit_code": exit_code,
                "duration_ms": duration_ms,
            },
        )
