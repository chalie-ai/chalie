from __future__ import annotations

import json
import logging
import os
import subprocess
import tempfile
import threading
import time
from pathlib import Path
from typing import ClassVar, Optional, cast

from contracts.provider_client import ProviderClient
from services.llm_clients.context_window import DEFAULT_WINDOW
from services.llm_clients.socket_abort import SocketAbort
from services.llm_clients.thinking_map import CODEX_REASONING_EFFORTS
from services.llm_transport import ProviderHttpError, StreamDelta, WireRequest
from exceptions import (
    ContextLimit,
    ProviderResponseError,
)
from services.provider_api import (
    ProviderApiRequest,
    ProviderApiResponse,
    is_token_limit_message,
)

logger = logging.getLogger(__name__)


def _codex_home() -> Path:
    return Path(os.environ.get("CODEX_HOME") or (Path.home() / ".codex"))


def list_codex_models() -> list[dict[str, str | None]]:
    try:
        cache_path = _codex_home() / "models_cache.json"
        if not cache_path.is_file():
            return []
        data = json.loads(cache_path.read_text())
        if not isinstance(data, dict):
            return []
        models = data.get("models", [])
        if not isinstance(models, list):
            return []
        return [
            {"id": m["slug"], "display_name": m.get("display_name")}
            for m in models
            if isinstance(m, dict) and m.get("slug")
        ]
    except (OSError, json.JSONDecodeError, KeyError, TypeError):
        return []


def codex_model_context_window(slug: str | None) -> int | None:
    if not slug:
        return None
    try:
        cache_path = _codex_home() / "models_cache.json"
        if not cache_path.is_file():
            return None
        data = json.loads(cache_path.read_text())
        if not isinstance(data, dict):
            return None
        for m in data.get("models", []):
            if isinstance(m, dict) and m.get("slug") == slug:
                ctx = m.get("context_window")
                return int(ctx) if isinstance(ctx, int) else None
        return None
    except (OSError, json.JSONDecodeError, KeyError, TypeError):
        return None


def _extract_text(content: object) -> str:
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        return "".join(
            part.get("text", "") for part in content if isinstance(part, dict) and part.get("text")
        )
    return ""


def _flatten_prompt(system: str, messages: list[dict[str, object]]) -> str:
    parts: list[str] = []
    if system:
        parts.append(f"System instructions:\n{system}\n")

    for msg in messages:
        role = str(msg.get("role", "user"))
        content = msg.get("content", "")
        text = _extract_text(content)

        if msg.get("images"):
            logger.warning(
                "[CodexCliClient] Dropping images from message (role=%s) — codex_cli is chat-only",
                role,
            )

        if msg.get("tool_calls"):
            logger.warning(
                "[CodexCliClient] Dropping tool_calls from message (role=%s) — codex_cli is chat-only",
                role,
            )

        prefix = {"assistant": "Assistant: ", "user": "User: ", "tool": "Tool: "}.get(role, "")
        if text:
            parts.append(f"{prefix}{text}")

    return "\n\n".join(parts)


def _parse_jsonl(stdout: str) -> tuple[str, dict[str, Optional[int]], list[str], Optional[str]]:
    agent_text = ""
    usage: dict[str, Optional[int]] = {
        "tokens_input": None,
        "tokens_output": None,
        "tokens_thinking": None,
        "tokens_cache_read": None,
    }
    errors: list[str] = []
    thinking_parts: list[str] = []

    for line in stdout.splitlines():
        line = line.strip()
        if not line:
            continue
        try:
            obj = json.loads(line)
        except json.JSONDecodeError:
            continue

        if not isinstance(obj, dict):
            continue

        obj_type = obj.get("type")

        if obj_type == "item.completed":
            item = obj.get("item")
            if isinstance(item, dict) and item.get("type") == "agent_message":
                text = item.get("text", "")
                if isinstance(text, str) and text:
                    agent_text += text
            elif isinstance(item, dict) and item.get("type") == "reasoning":
                text = item.get("text", "")
                if isinstance(text, str) and text:
                    thinking_parts.append(text)

        elif obj_type == "turn.completed":
            usage_data = obj.get("usage", {})
            if isinstance(usage_data, dict):
                input_tokens = usage_data.get("input_tokens")
                cached = usage_data.get("cached_input_tokens")
                usage["tokens_input"] = (
                    input_tokens - (cached or 0) if isinstance(input_tokens, int) else None
                )
                usage["tokens_output"] = usage_data.get("output_tokens")
                usage["tokens_thinking"] = usage_data.get("reasoning_output_tokens")
                usage["tokens_cache_read"] = cached

        elif obj_type == "error":
            msg = obj.get("message", "")
            if isinstance(msg, str) and msg:
                errors.append(msg)
        elif obj_type == "turn.failed":
            err = obj.get("error", {})
            if isinstance(err, dict):
                msg = err.get("message", "")
                if isinstance(msg, str) and msg:
                    errors.append(msg)

    thinking_block = '\n'.join(thinking_parts) or None
    return agent_text, usage, errors, thinking_block


class CliTransport:
    def execute(self, client: "ProviderClient", wire: WireRequest) -> ProviderApiResponse:
        codex = cast("CodexCliClient", client)
        start = time.time()
        argv = cast("list[str]", wire.body["argv"])
        prompt = cast("str", wire.body["stdin"])

        env = os.environ.copy()
        for key in cast("list[str]", wire.body["remove_env"]):
            env.pop(key, None)

        proc: Optional[subprocess.Popen[str]] = None
        try:
            with codex._lock:
                if codex._aborted:
                    raise ProviderResponseError("codex exec aborted", response_code=0, provider='codex_cli')
                proc = subprocess.Popen(
                    argv,
                    stdin=subprocess.PIPE,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                    text=True,
                    env=env,
                )
                codex._proc = proc
            stdout, stderr = proc.communicate(input=prompt)
        except FileNotFoundError as exc:
            raise ProviderResponseError(
                "Codex CLI not found on PATH — install the codex CLI and run `codex login`",
                response_code=0,
                provider='codex_cli',
            ) from exc

        latency_ms = int((time.time() - start) * 1000)
        return client.parse({
            "stdout": stdout or "",
            "stderr": stderr or "",
            "returncode": proc.returncode if proc is not None else 0,
            "output_file": cast("str", wire.body["output_file"]),
        }, latency_ms)


class CodexCliClient(ProviderClient):
    CONTENT_FIELD_LABEL: ClassVar[str] = "item.completed.text"

    PLATFORM: ClassVar[str] = 'codex_cli'
    LABEL: ClassVar[str] = 'Codex CLI (OpenAI)'
    DEFAULT_BASE_URL: ClassVar[str] = ''
    REQUIRES_KEY: ClassVar[bool] = False
    REQUIRES_HOST: ClassVar[bool] = False

    STREAMS: ClassVar[bool] = False

    RATE_LIMIT_PROVIDER: ClassVar[str] = 'codex_cli'

    TRANSPORT: ClassVar[type[CliTransport]] = CliTransport

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, str | None]] | None, str | None]:
        from services.provider_probe import fetch_codex_models  # noqa: PLC0415
        return fetch_codex_models()

    def __init__(self, config: dict[str, object]) -> None:
        self._config = config
        self.model: str = cast(str, config.get('model') or '')
        self._lock = threading.Lock()
        self._proc: Optional[subprocess.Popen[str]] = None
        self._aborted = False
        self.socket_abort = SocketAbort()

    def abort(self) -> None:
        with self._lock:
            self._aborted = True
            proc = self._proc
        if proc is not None:
            proc.kill()

    def wire(self, dto: ProviderApiRequest) -> WireRequest:
        prompt = _flatten_prompt(dto.system, dto.messages)

        tmpdir = tempfile.mkdtemp(prefix="chalie-codex-")
        outfile = Path(tmpdir) / "out.txt"

        codex_bin = os.environ.get("CODEX_BIN", "codex")
        argv: list[str] = [
            codex_bin, "exec", "--json", "--skip-git-repo-check",
            "--sandbox", "read-only", "--ephemeral",
            "-C", tmpdir, "-o", str(outfile),
        ]
        if self.model:
            argv += ["-m", self.model]
        effort = CODEX_REASONING_EFFORTS.get(dto.thinking_mode)
        if effort:
            argv += ["-c", f"model_reasoning_effort={effort}"]
        argv.append("-")

        return WireRequest(
            url="codex:exec",
            headers={},
            body={
                "argv": argv,
                "stdin": prompt,
                "remove_env": ["OPENAI_API_KEY", "OPENAI_BASE_URL"],
                "output_file": str(outfile),
            },
        )

    def streamed(self, wire: WireRequest) -> WireRequest:
        return wire

    def fold(self, acc: dict[str, object], event: dict[str, object]) -> StreamDelta:
        return StreamDelta()

    def degrade(self, wire: WireRequest, err: ProviderHttpError) -> WireRequest | None:
        return None

    def parse(self, payload: dict[str, object], latency_ms: int) -> ProviderApiResponse:
        stdout = cast("str", payload.get("stdout") or "")
        stderr = cast("str", payload.get("stderr") or "")
        returncode = cast("int", payload.get("returncode", 0))
        output_file = Path(cast("str", payload.get("output_file") or ""))

        if returncode != 0:
            err_text = (stderr.strip() or stdout.strip() or f"codex exited {returncode}")
            if is_token_limit_message(err_text):
                raise ContextLimit(
                    f"codex rejected payload (token limit): {err_text}",
                    provider='codex_cli',
                    model=self.model or "codex",
                )
            raise ProviderResponseError(
                err_text,
                response_code=0,
                provider='codex_cli',
            )

        jsonl_text, usage, errors, thinking_block = _parse_jsonl(stdout)

        agent_text = ""
        try:
            if output_file.is_file() and output_file.stat().st_size > 0:
                agent_text = output_file.read_text().strip()
        except OSError:
            pass
        if not agent_text:
            agent_text = jsonl_text

        if errors and not agent_text:
            if is_token_limit_message(errors[0]):
                raise ContextLimit(
                    f"codex rejected payload (token limit): {errors[0]}",
                    provider='codex_cli',
                    model=self.model or "codex",
                )
            raise ProviderResponseError(
                errors[0],
                response_code=0,
                provider='codex_cli',
            )

        tokens_input = usage.get("tokens_input")
        tokens_output = usage.get("tokens_output")
        tokens_thinking = usage.get("tokens_thinking")
        tokens_cache_read = usage.get("tokens_cache_read")

        log_fn = logger.info if (agent_text and agent_text.strip()) else logger.warning
        log_fn(
            "[CodexCliClient] model=%s tokens=%s+%s latency=%dms",
            self.model or "codex",
            tokens_input,
            tokens_output,
            latency_ms,
        )

        return ProviderApiResponse(
            text=agent_text,
            model=self.model or "codex",
            provider='codex_cli',
            tokens_input=tokens_input,
            tokens_output=tokens_output,
            tokens_thinking=tokens_thinking,
            tokens_cache_read=tokens_cache_read,
            tool_calls=None,
            stop_reason='stop',
            latency_ms=latency_ms,
            thinking_block=thinking_block,
            response_code=200,
        )

    def get_context_limit(self) -> int | None:
        cached = codex_model_context_window(self.model)
        if cached is not None:
            return cached
        window = DEFAULT_WINDOW
        logger.info(
            "[CodexCliClient] No cached context window for model=%s — using the "
            "DEFAULT_WINDOW %d", self.model, window,
        )
        return window
