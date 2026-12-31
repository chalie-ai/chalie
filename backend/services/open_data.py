from collections.abc import Mapping, Sequence
from typing import TypeAlias

import requests

from services.llm_service import _APP_URL, _app_user_agent

OPEN_DATA_TIMEOUT_SECONDS = 15

_Json: TypeAlias = (
    None | bool | int | float | str | Sequence["_Json"] | Mapping[str, "_Json"]
)


def request_open_data(
    method: str,
    url: str,
    *,
    params: Mapping[str, str | int | float] | None = None,
    json: Mapping[str, _Json] | None = None,
    timeout: float = OPEN_DATA_TIMEOUT_SECONDS,
    read_refusal: bool = False,
) -> object:
    response = requests.request(
        method,
        url,
        params=params,
        json=json,
        headers={"User-Agent": f"{_app_user_agent()} (+{_APP_URL})"},
        timeout=timeout,
    )
    if not (read_refusal and response.status_code == 400):
        response.raise_for_status()
    return response.json()
