from __future__ import annotations

from typing import ClassVar, cast

from flask.typing import ResponseReturnValue

from api.action import Action
from api.endpoint import DocumentedResponse
from exceptions import EndpointError
from api.request import Request
from api.request.provider_models import ListModelsRequest
from api.response.provider_models import ListModelsResult, ModelInfo
from services.llm_clients.registry import PROVIDERS_BY_PLATFORM
from services.provider_db_service import ProviderDbService


class ProviderListModels(Action):
    """Action fetching the live model list for a platform+credentials pair."""

    owner_only_methods: ClassVar[frozenset[str]] = frozenset({"post"})
    master_only: ClassVar[bool] = True
    request_dto: ClassVar[type[Request] | None] = ListModelsRequest
    response_dto = {"post": DocumentedResponse(ListModelsResult)}

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        self.require_create_sentinel(id)
        dto = cast(ListModelsRequest, data)
        platform = dto.platform.strip().lower()

        client_class = PROVIDERS_BY_PLATFORM.get(platform)
        if client_class is None:
            raise EndpointError(f"Unsupported platform '{platform}'")

        host = (dto.host or '').strip()
        api_key = (dto.api_key or '').strip()
        if dto.provider_id is not None:
            stored = ProviderDbService().get_provider_by_id(dto.provider_id)
            if stored is not None:
                host = host or str(stored.get('host') or '')
                api_key = api_key or str(stored.get('api_key') or '')

        models, err = client_class.fetch_models(host, api_key)

        if err is not None:
            return ListModelsResult(models=[], error=err).single()
        return ListModelsResult(
            models=[
                ModelInfo(
                    id=cast(str, m['id']),
                    display_name=cast(str | None, m.get('display_name')),
                    context_window=cast(int | None, m.get('context_window')),
                )
                for m in (models or [])
            ],
        ).single()
