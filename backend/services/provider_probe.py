from __future__ import annotations

import ipaddress
import logging
import socket
from collections.abc import Sequence
from dataclasses import dataclass
from typing import Callable, cast
from urllib.parse import urlparse

import requests as req

from configs.enums.provider_type import ProviderType
from configs.enums.thinking_level import ThinkingLevel
from services.llm_clients.openai_compatible import (
    OpenAICompatibleClient,
    _positive_int,
    _resolve_path,
)
from services.provider_db_service import (
    PROVIDER_IN_USE_MSG,
    missing_host_msg,
    missing_key_msg,
)

logger = logging.getLogger(__name__)

DUPLICATE_NAME_MSG = "A provider with that name already exists"


def _build_safe_validation_messages() -> set[str]:
    from services.llm_clients.registry import PROVIDERS_BY_PLATFORM  # noqa: PLC0415

    messages = {"'model' is required", PROVIDER_IN_USE_MSG}
    for platform in PROVIDERS_BY_PLATFORM:
        messages.add(missing_host_msg(platform))
        messages.add(missing_key_msg(platform))
    return messages


SAFE_VALIDATION_MESSAGES = _build_safe_validation_messages()


def safe_validation_msg(exc: ValueError) -> str:
    msg = str(exc)
    if msg in SAFE_VALIDATION_MESSAGES:
        return msg
    return "Invalid provider configuration"


def invalidate_provider_cache() -> None:
    try:
        from services.provider_cache_service import ProviderCacheService  # noqa: PLC0415
        ProviderCacheService.invalidate()
    except Exception as e:
        logger.warning(f"[Provider probe] Failed to invalidate provider cache: {e}")


_SSRF_BLOCKED_HOSTS = {
    '169.254.169.254',
    '100.100.100.200',
    'metadata.google.internal',
    'metadata',
}


def normalise_ollama_host(host: str) -> str:
    host = (host or '').strip().rstrip('/')
    if host and '://' not in host:
        host = 'http://' + host
    return host or 'http://localhost:11434'


def validate_ollama_host(host: str) -> tuple[str | None, str | None]:
    safe = normalise_ollama_host(host)
    parsed = urlparse(safe)
    if parsed.scheme not in ('http', 'https'):
        return None, f"Unsupported scheme '{parsed.scheme}' — use http or https"
    hostname = (parsed.hostname or '').lower()
    if not hostname:
        return None, "Host is required"
    if hostname in _SSRF_BLOCKED_HOSTS:
        return None, "Host is not allowed"
    try:
        addr = ipaddress.ip_address(hostname)
        if addr.is_link_local or addr.is_multicast or addr.is_reserved or addr.is_unspecified:
            return None, "Host is not allowed"
    except ValueError:
        try:
            resolved = socket.getaddrinfo(hostname, None, proto=socket.IPPROTO_TCP)
            for _, _, _, _, sockaddr in resolved:
                ip_str = sockaddr[0]
                if ip_str in _SSRF_BLOCKED_HOSTS:
                    return None, "Host is not allowed"
                ip = ipaddress.ip_address(ip_str)
                if ip.is_link_local or ip.is_multicast or ip.is_unspecified:
                    return None, "Host is not allowed"
        except socket.gaierror:
            return None, "Cannot resolve hostname"
    return safe, None


_LIST_MODELS_TIMEOUT = 8

_OPENAI_PREFIX_OK = ('gpt-', 'o1', 'o3', 'o4', 'o5')
_OPENAI_DENY_SUBSTR = (
    'audio', 'realtime', 'image', 'tts', 'whisper', 'embedding', 'moderation',
)


def _window_from_entry(
    entry: dict[str, object], window_fields: Sequence[str],
) -> int | None:
    for path in window_fields:
        window = _positive_int(_resolve_path(entry, path))
        if window is not None:
            return window
    return None


def fetch_ollama_models(host: str) -> tuple[list[dict[str, object]] | None, str | None]:
    safe_host, err = validate_ollama_host(host)
    if err is not None:
        return None, err
    try:
        r = req.get(f"{cast(str, safe_host)}/api/tags", timeout=_LIST_MODELS_TIMEOUT)
        r.raise_for_status()
        models_data = r.json()
        models = []
        for m in (models_data.get('models') or []):
            name = m.get('name') or m.get('model', '')
            if name:
                models.append({"id": name, "display_name": None, "context_window": None})
        return models, None
    except req.exceptions.ConnectionError:
        return None, f"Cannot connect to {safe_host} — is the service running?"
    except req.exceptions.Timeout:
        return None, f"Connection to {safe_host} timed out"
    except Exception as e:
        logger.warning(f"[Provider probe] Ollama model list failed: {type(e).__name__}: {e}")
        return None, "Failed to fetch Ollama models"


def fetch_openai_models(api_key: str) -> tuple[list[dict[str, object]] | None, str | None]:
    if not api_key:
        return None, "API key is required"
    try:
        r = req.get(
            'https://api.openai.com/v1/models',
            headers={'Authorization': f'Bearer {api_key}'},
            timeout=_LIST_MODELS_TIMEOUT,
        )
        if r.status_code in (401, 403):
            return None, "Invalid API key"
        if not r.ok:
            return None, f"OpenAI API returned {r.status_code}"
        data = r.json()
        items = data.get('data') or []
        kept = []
        for m in items:
            mid = m.get('id') or ''
            if not mid or not mid.startswith(_OPENAI_PREFIX_OK):
                continue
            lid = mid.lower()
            if any(bad in lid for bad in _OPENAI_DENY_SUBSTR):
                continue
            kept.append(m)
        kept.sort(key=lambda m: m.get('created') or 0, reverse=True)
        return [{"id": m['id'], "display_name": None, "context_window": None} for m in kept], None
    except req.exceptions.ConnectionError:
        return None, "Cannot connect to OpenAI API"
    except req.exceptions.Timeout:
        return None, "OpenAI API request timed out"
    except Exception as e:
        logger.warning(f"[Provider probe] OpenAI model list failed: {type(e).__name__}: {e}")
        return None, "OpenAI API request failed"


def fetch_anthropic_models(api_key: str) -> tuple[list[dict[str, object]] | None, str | None]:
    if not api_key:
        return None, "API key is required"
    try:
        r = req.get(
            'https://api.anthropic.com/v1/models',
            params={'limit': 1000},
            headers={
                'x-api-key': api_key,
                'anthropic-version': '2023-06-01',
            },
            timeout=_LIST_MODELS_TIMEOUT,
        )
        if r.status_code in (401, 403):
            return None, "Invalid API key"
        if not r.ok:
            return None, f"Anthropic API returned {r.status_code}"
        data = r.json()
        items = list(data.get('data') or [])
        items.sort(key=lambda m: m.get('created_at') or '', reverse=True)
        models = []
        for m in items:
            mid = m.get('id')
            if not mid:
                continue
            models.append({
                "id": mid,
                "display_name": m.get('display_name'),
                "context_window": _positive_int(m.get('max_input_tokens')),
            })
        return models, None
    except req.exceptions.ConnectionError:
        return None, "Cannot connect to Anthropic API"
    except req.exceptions.Timeout:
        return None, "Anthropic API request timed out"
    except Exception as e:
        logger.warning(f"[Provider probe] Anthropic model list failed: {type(e).__name__}: {e}")
        return None, "Anthropic API request failed"


_GEMINI_MODELS_URL = 'https://generativelanguage.googleapis.com/v1beta/models'
_GEMINI_MAX_PAGES = 10


def fetch_gemini_models(api_key: str) -> tuple[list[dict[str, object]] | None, str | None]:
    if not api_key:
        return None, "API key is required"
    try:
        models = []
        page_token = None
        for _ in range(_GEMINI_MAX_PAGES):
            params: dict[str, str | int] = {'pageSize': 1000}
            if page_token:
                params['pageToken'] = page_token
            r = req.get(
                _GEMINI_MODELS_URL,
                params=params,
                headers={'x-goog-api-key': api_key},
                timeout=_LIST_MODELS_TIMEOUT,
            )
            if r.status_code in (400, 401, 403):
                return None, "Invalid API key"
            if not r.ok:
                return None, f"Gemini API returned {r.status_code}"
            data = r.json()
            for m in (data.get('models') or []):
                methods = m.get('supportedGenerationMethods') or []
                if 'generateContent' not in methods:
                    continue
                name = m.get('name') or ''
                mid = name[len('models/'):] if name.startswith('models/') else name
                if not mid:
                    continue
                models.append({
                    "id": mid,
                    "display_name": m.get('displayName'),
                    "context_window": _positive_int(m.get('input_token_limit')),
                })
            page_token = data.get('nextPageToken')
            if not page_token:
                break
        return models, None
    except req.exceptions.ConnectionError:
        return None, "Cannot connect to Gemini API"
    except req.exceptions.Timeout:
        return None, "Gemini API request timed out"
    except Exception as e:
        logger.warning(f"[Provider probe] Gemini model list failed: {type(e).__name__}: {e}")
        return None, "Gemini API request failed"


_COHERE_MAX_PAGES = 10


def fetch_cohere_models(
    base_url: str, api_key: str,
) -> tuple[list[dict[str, object]] | None, str | None]:
    if not api_key:
        return None, "API key is required"
    safe_base, err = validate_ollama_host(base_url)
    if err is not None:
        return None, err
    url = cast(str, safe_base) + '/models'
    try:
        models: list[dict[str, object]] = []
        page_token = None
        for _ in range(_COHERE_MAX_PAGES):
            params: dict[str, str | int] = {'endpoint': 'chat', 'page_size': 1000}
            if page_token:
                params['page_token'] = page_token
            r = req.get(
                url,
                params=params,
                headers={'Authorization': f'Bearer {api_key}'},
                timeout=_LIST_MODELS_TIMEOUT,
            )
            if r.status_code in (401, 403):
                return None, "Invalid API key"
            if not r.ok:
                return None, f"API returned {r.status_code}"
            data = r.json()
            for m in (data.get('models') or []):
                name = m.get('name')
                if not name:
                    continue
                length = m.get('context_length')
                if isinstance(length, float):
                    length = int(length)
                models.append({
                    "id": name,
                    "display_name": None,
                    "context_window": _positive_int(length),
                })
            page_token = data.get('next_page_token')
            if not page_token:
                break
        models.sort(key=lambda m: cast(str, m['id']))
        return models, None
    except req.exceptions.ConnectionError:
        return None, f"Cannot connect to {safe_base}"
    except req.exceptions.Timeout:
        return None, f"Request to {safe_base} timed out"
    except Exception as e:
        logger.warning(f"[Provider probe] Cohere model list failed: {type(e).__name__}: {e}")
        return None, "Cohere API request failed"


def _is_bad_key_body(text: str) -> bool:
    el = (text or '').lower()
    return 'incorrect api key' in el or 'invalid api key' in el


def fetch_openai_compatible_models(
    host: str, api_key: str,
    keep: Callable[[dict[str, object]], bool] | None = None,
    window_fields: Sequence[str] = OpenAICompatibleClient.WINDOW_FIELDS,
) -> tuple[list[dict[str, object]] | None, str | None]:
    if not host:
        return None, "Host URL is required"
    safe_host, err = validate_ollama_host(host)
    if err is not None:
        return None, err
    url = cast(str, safe_host).rstrip('/') + '/models'
    headers = {'Authorization': f'Bearer {api_key}'} if api_key else {}
    try:
        r = req.get(
            url,
            headers=headers,
            timeout=_LIST_MODELS_TIMEOUT,
        )
        if r.status_code in (401, 403) or (r.status_code == 400 and _is_bad_key_body(r.text)):
            return None, "Invalid API key"
        if not r.ok:
            return None, f"API returned {r.status_code}"
        data = r.json()
        items = data if isinstance(data, list) else data.get('data') or []
        models: list[dict[str, object]] = []
        for m in items:
            if isinstance(m, str):
                models.append({"id": m, "display_name": None, "context_window": None})
                continue
            if keep is not None and not keep(m):
                continue
            mid = m.get('id') or m.get('name') or ''
            if not mid:
                continue
            models.append({
                "id": mid,
                "display_name": m.get('display_name'),
                "context_window": _window_from_entry(m, window_fields),
            })
        models.sort(key=lambda m: cast(str, m['id']))
        return models, None
    except req.exceptions.ConnectionError:
        return None, f"Cannot connect to {safe_host}"
    except req.exceptions.Timeout:
        return None, f"Request to {safe_host} timed out"
    except Exception as e:
        logger.warning(f"[Provider probe] OpenAI-compatible model list failed: {type(e).__name__}: {e}")
        return None, "Failed to fetch models"


def fetch_codex_models() -> tuple[list[dict[str, object]] | None, str | None]:
    from services.llm_clients.codex_cli import list_codex_models  # noqa: PLC0415
    models = list_codex_models()
    if not models:
        return None, "Codex CLI not initialised — install the codex CLI and run `codex login`"
    return models, None


def map_api_error(error_str: str, platform: str, model: str) -> str:
    el = error_str.lower()
    if any(k in el for k in ('authentication', 'auth_token', 'api_key', 'invalid_api', 'incorrect api key', 'invalid api key', '401', 'unauthorized', 'invalid x-api-key')):
        return "Invalid API key"
    if any(k in el for k in ('model_not_found', 'not found', 'does not exist', 'no such model', '404')):
        return f"Model '{model}' not found — check the model name"
    if any(k in el for k in ('quota', 'rate_limit', 'rate limit', '429', 'too many')):
        return "API quota exceeded or rate limited — try again later"
    if any(k in el for k in ('timeout', 'timed out')):
        return f"Connection to {platform} timed out after 10s"
    if any(k in el for k in ('connectionerror', 'connection refused', 'connect')):
        return f"Cannot connect to {platform} — is the service running?"
    if any(k in el for k in ('network', 'ssl')):
        return "Network error — check your internet connection"
    logger.warning("[Provider probe] Unmapped upstream provider error for platform=%s model=%s: %s", platform, model, error_str)
    return "Upstream provider error"


@dataclass
class ConnectionCheck:

    success: bool
    model: str | None = None
    latency_ms: int | None = None
    message: str | None = None
    error: str | None = None
    hint: str | None = None


def check_ollama_provider(host: str, model: str, start: float) -> ConnectionCheck:
    import time
    available, err = fetch_ollama_models(host)
    latency_ms = int((time.time() - start) * 1000)

    if err is not None:
        return ConnectionCheck(success=False, error=err)

    available_names = [cast(str, m['id']) for m in (available or [])]
    model_base = model.split(':')[0]
    model_found = any(
        m == model or m.startswith(model + ':') or m.split(':')[0] == model_base
        for m in available_names
    )

    if not model_found and not available_names:
        return ConnectionCheck(
            success=True, model=model, latency_ms=latency_ms,
            message="Connected to Ollama (no models installed yet)",
        )

    if not model_found:
        return ConnectionCheck(
            success=False,
            error=f"Model '{model}' not found on this Ollama instance.",
            hint=f"Run: ollama pull {model}  ·  Available: {', '.join(available_names[:5])}",
        )

    return ConnectionCheck(
        success=True, model=model, latency_ms=latency_ms,
        message=f"Connected · {len(available_names)} model(s) available",
    )


def _provider_error_text(exc: BaseException) -> str:
    import openai as openai_mod  # noqa: PLC0415
    parts = [str(exc)]
    for candidate in (exc, exc.__cause__, exc.__context__):
        if isinstance(candidate, openai_mod.APIStatusError):
            for extra in (candidate.message, candidate.body):
                if extra is None:
                    continue
                text = str(extra)
                if text and text not in parts:
                    parts.append(text)
    return ' | '.join(parts)


def check_api_provider(api_key: str | None, host: str | None, platform: str, model: str, start: float) -> ConnectionCheck:
    import time

    from services.llm_clients.registry import platform_requires_key

    if not api_key and platform_requires_key(platform):
        return ConnectionCheck(
            success=False,
            error="API key is required for this provider",
            hint="Enter your API key in the field above",
        )

    try:
        test_config: dict[str, object] = {
            'platform': platform, 'model': model, 'api_key': api_key,
        }
        if host:
            test_config['host'] = host
        from services.provider_api import ProviderApiRequest
        from services.provider_service import ProviderService
        dto = ProviderApiRequest(
            system="You are a test assistant.",
            messages=[{"role": "user", "content": "Say: ok"}],
            type=ProviderType.CHAT,
            thinking_mode=ThinkingLevel.NONE,
            cache_prefix=False,
            max_tokens=256,
        )
        ProviderService.call(test_config, dto, user_id=None)
        latency_ms = int((time.time() - start) * 1000)
        return ConnectionCheck(success=True, model=model, latency_ms=latency_ms, message="Connected successfully")
    except Exception as e:
        return ConnectionCheck(success=False, error=map_api_error(_provider_error_text(e), platform, model))

def check_codex_provider(model: str, start: float) -> ConnectionCheck:
    import os
    import subprocess
    import time

    from services.llm_clients.codex_cli import _codex_home
    binary = os.environ.get("CODEX_BIN", "codex")
    try:
        proc = subprocess.run(
            [binary, "--version"], capture_output=True, text=True, timeout=10,
        )
    except (FileNotFoundError, subprocess.SubprocessError):
        return ConnectionCheck(
            success=False,
            error="Codex CLI not found",
            hint="Install the codex CLI and ensure it is on PATH",
        )
    if proc.returncode != 0:
        return ConnectionCheck(
            success=False,
            error="Codex CLI not found",
            hint="Install the codex CLI and ensure it is on PATH",
        )

    if not (_codex_home() / "auth.json").exists():
        return ConnectionCheck(
            success=False,
            error="Codex CLI is not logged in",
            hint="Run `codex login`",
        )

    latency_ms = int((time.time() - start) * 1000)
    return ConnectionCheck(
        success=True, model=model, latency_ms=latency_ms,
        message=f"Codex CLI ready ({(proc.stdout or '').strip()})",
    )
