# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import time
from dataclasses import dataclass
from typing import TYPE_CHECKING, cast

import httpx

from exceptions import ContextLimit, ProviderResponseError, RateLimitError
from services.llm_clients.retry_after import retry_after_from_exc
from services.provider_api import is_token_limit_message

if TYPE_CHECKING:
    from contracts.provider_client import ProviderClient
    from services.provider_api import ProviderApiResponse


@dataclass(frozen=True)
class WireRequest:
    """One provider call as pure data: URL, headers and JSON body."""

    url: str
    headers: dict[str, str]
    body: dict[str, object]


class ProviderHttpError(Exception):
    """A non-2xx provider reply, formatted exactly like the vendor SDK errors."""

    def __init__(self, status_code: int, response: httpx.Response, body: object) -> None:
        super().__init__(f"Error code: {status_code} - {body if body is not None else response.text}")
        self.status_code = status_code
        self.response = response
        self.body = body


class PlainTransport:
    """Runs a WireRequest over httpx, retrying non-2xx replies through the client's degrade ladder."""

    def execute(self, client: "ProviderClient", wire: WireRequest) -> "ProviderApiResponse":
        current = wire
        while True:
            try:
                return self._attempt(client, current)
            except ProviderHttpError as err:
                mapped = map_error(client, err)
                if isinstance(mapped, (RateLimitError, ContextLimit)):
                    raise mapped from err
                fallback = client.degrade(current, err)
                if fallback is None:
                    raise mapped from err
                current = fallback

    def _attempt(self, client: "ProviderClient", wire: WireRequest) -> "ProviderApiResponse":
        try:
            with httpx.Client(timeout=None, event_hooks=client.socket_abort.hooks()) as http:
                start = time.time()
                resp = http.post(wire.url, json=wire.body, headers=wire.headers)
                latency_ms = int((time.time() - start) * 1000)
            if not resp.is_success:
                raise ProviderHttpError(resp.status_code, resp, _parsed_body(resp))
            return client.parse(_json_object(resp), latency_ms)
        except httpx.TransportError as exc:
            raise ProviderResponseError(str(exc), response_code=0, provider=client.PLATFORM) from exc


def map_error(client: "ProviderClient", err: ProviderHttpError) -> Exception:
    retry_after = retry_after_from_exc(err)
    error = _error_object(err.body)
    if err.status_code == 429 or error.get('status') == 'RESOURCE_EXHAUSTED':
        return RateLimitError(
            str(err), provider=client.RATE_LIMIT_PROVIDER, retry_after_s=retry_after,
        )
    if _is_context_limit(err):
        return ContextLimit(
            f"Provider rejected payload (context length): {err}",
            provider=_config_platform(client),
            model=client.model,
        )
    return ProviderResponseError(
        str(err), response_code=err.status_code, provider=client.PLATFORM,
        retry_after_s=retry_after,
    )


def _is_context_limit(err: ProviderHttpError) -> bool:
    if err.status_code == 413:
        return True
    error = _error_object(err.body)
    return (
        error.get('code') == 'context_length_exceeded'
        or 'context_length_exceeded' in str(err).lower()
        or is_token_limit_message(str(err))
    )


def _config_platform(client: "ProviderClient") -> str:
    platform = getattr(client, 'platform', None)
    return platform if isinstance(platform, str) and platform else client.PLATFORM


def _error_object(body: object) -> dict[str, object]:
    if isinstance(body, dict):
        error = body.get('error')
        if isinstance(error, dict):
            return cast('dict[str, object]', error)
    return {}


def _parsed_body(resp: httpx.Response) -> object:
    try:
        return cast('object', resp.json())
    except ValueError:
        return None


def _json_object(resp: httpx.Response) -> dict[str, object]:
    return cast('dict[str, object]', resp.json())