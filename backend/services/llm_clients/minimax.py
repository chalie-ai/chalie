from __future__ import annotations

from collections.abc import Mapping
from typing import IO, TYPE_CHECKING, ClassVar, cast
from urllib.parse import urlsplit

import httpx

if TYPE_CHECKING:
    import anthropic as _anthropic_mod

from configs.enums.thinking_level import ThinkingLevel
from exceptions import ProviderResponseError, RateLimitError
from services.llm_clients import media
from services.llm_clients.anthropic import AnthropicClient
from services.llm_clients.context_window import DEFAULT_WINDOW
from services.llm_clients.model_efforts import effort_for
from services.llm_clients.retry_after import retry_after_from_exc
from services.llm_clients.thinking_map import ANTHROPIC_EFFORTS
from services.llm_clients.uploads import CallUploads
from services.provider_api import ProviderApiRequest, ProviderApiResponse

_REGIONS: tuple[tuple[str, str], ...] = (
    ('Global', 'https://api.minimax.io/anthropic'),
    ('China', 'https://api.minimax.cn/anthropic'),
)

_VIDEO_PURPOSE = 'video_understanding'
_BASE_RESP_CODES: dict[int, int] = {2013: 400, 1004: 401, 2049: 401}


def _base_resp(reply: object) -> dict[str, object] | None:
    if not isinstance(reply, dict):
        return None
    base = reply.get('base_resp')
    return cast(dict[str, object], base) if isinstance(base, dict) else None


class MiniMaxClient(AnthropicClient):
    """MiniMax over its Anthropic-compatible endpoint."""

    PLATFORM: ClassVar[str] = 'minimax'
    MODELS_DEV_PROVIDER: ClassVar[str | None] = 'minimax'
    LABEL: ClassVar[str] = 'MiniMax'
    GROUP: ClassVar[str] = 'hosted'
    DESCRIPTION: ClassVar[str] = 'API key'
    ALIASES: ClassVar[tuple[str, ...]] = ('china', 'global')
    DEFAULT_BASE_URL: ClassVar[str] = _REGIONS[0][1]
    REGIONS: ClassVar[tuple[tuple[str, str], ...]] = _REGIONS
    REQUIRES_KEY: ClassVar[bool] = True
    REQUIRES_HOST: ClassVar[bool] = True

    @classmethod
    def _origin(cls, host: object) -> str:
        parsed = urlsplit(str(host or cls.DEFAULT_BASE_URL))
        return f"{parsed.scheme}://{parsed.netloc}"

    @classmethod
    def fetch_models(
        cls, host: str, api_key: str,
    ) -> tuple[list[dict[str, object]] | None, str | None]:
        from services.provider_probe import fetch_openai_compatible_models  # noqa: PLC0415
        return fetch_openai_compatible_models(f"{cls._origin(host)}/v1", api_key)

    def __init__(self, config: dict[str, object]) -> None:
        super().__init__(config)
        self._uploads = CallUploads(config)

    def send(self, dto: ProviderApiRequest) -> ProviderApiResponse:
        with self._uploads:
            return super().send(dto)

    def delete_upload(self, file_id: str) -> None:
        self._files_post('delete', body={'file_id': int(file_id), 'purpose': _VIDEO_PURPOSE})

    def _files_post(
        self, action: str, *,
        fields: Mapping[str, str] | None = None,
        uploads: Mapping[str, tuple[str, IO[bytes], str]] | None = None,
        body: Mapping[str, object] | None = None,
    ) -> dict[str, object]:
        from services.llm_service import _resolve_api_key  # noqa: PLC0415

        headers = {"Authorization": f"Bearer {_resolve_api_key(self._config)}"}
        url = f"{self._origin(self._config.get('host'))}/v1/files/{action}"
        try:
            with httpx.Client(timeout=None, event_hooks=self._abort.hooks()) as http:
                response = http.post(url, headers=headers, data=fields, files=uploads, json=body)
                response.raise_for_status()
        except httpx.HTTPStatusError as exc:
            raise self._http_error(exc) from exc
        except httpx.HTTPError as exc:
            raise ProviderResponseError(
                str(exc), response_code=0, provider=self.PLATFORM,
                retry_after_s=retry_after_from_exc(exc),
            ) from exc
        return self._file_reply(response)

    def _file_reply(self, response: httpx.Response) -> dict[str, object]:
        try:
            reply: object = response.json()
        except ValueError:
            reply = None
        base = _base_resp(reply) or {}
        code = base.get('status_code')
        if not isinstance(code, int):
            raise ProviderResponseError(
                response.text, response_code=response.status_code, provider=self.PLATFORM,
            )
        if code:
            raise self._base_error(code, str(base.get('status_msg', '')))
        return cast(dict[str, object], reply)

    def _http_error(self, exc: httpx.HTTPStatusError) -> ProviderResponseError:
        body = exc.response.text
        status = exc.response.status_code
        retry_after_s = retry_after_from_exc(exc)
        if status == 429:
            return RateLimitError(body, provider=self.PLATFORM, retry_after_s=retry_after_s)
        return ProviderResponseError(
            body, response_code=status, provider=self.PLATFORM, retry_after_s=retry_after_s,
        )

    def _base_error(self, code: int, message: str) -> ProviderResponseError:
        if code == 1002:
            return RateLimitError(message, provider=self.PLATFORM)
        return ProviderResponseError(
            message, response_code=_BASE_RESP_CODES.get(code, 0), provider=self.PLATFORM,
        )

    def _max_output(self, client: "_anthropic_mod.Anthropic") -> int | None:
        return None

    def _thinking_native(self, level: ThinkingLevel, max_tokens: int | None) -> dict[str, object]:
        if level == ThinkingLevel.NONE:
            return {'thinking': {'type': 'disabled'}}
        return {
            'thinking': {'type': 'adaptive'},
            'output_config': {
                'effort': effort_for(self.MODELS_DEV_PROVIDER, self.model, level) or ANTHROPIC_EFFORTS[level],
            },
        }

    def get_context_limit(self) -> int | None:
        return DEFAULT_WINDOW

    def _video_block(self, img: dict[str, object]) -> dict[str, object]:
        mime = str(img['mime_type'])
        if mime == 'video/quicktime':
            mime = 'video/mov'
        name, video = media.video_file(img)
        reply = self._files_post(
            'upload',
            fields={'purpose': _VIDEO_PURPOSE},
            uploads={'file': (name, video, mime)},
        )
        file = reply.get('file')
        file_id = file.get('file_id') if isinstance(file, dict) else None
        if file_id is None:
            raise ProviderResponseError(str(reply), response_code=0, provider=self.PLATFORM)
        self._uploads.add(str(file_id))
        return {
            "type": "video",
            "source": {"type": "url", "url": f"mm_file://{file_id}"},
        }
