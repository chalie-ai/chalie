from collections.abc import Mapping, Sequence
from typing import TypeAlias

import requests

OPEN_DATA_USER_AGENT = "Chalie/1.0 (+https://chalie.ai)"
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
) -> requests.Response:
    return requests.request(
        method,
        url,
        params=params,
        json=json,
        headers={"User-Agent": OPEN_DATA_USER_AGENT},
        timeout=timeout,
    )
