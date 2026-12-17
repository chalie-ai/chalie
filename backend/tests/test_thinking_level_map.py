import pytest

pytestmark = [pytest.mark.unit]


def _api_error(message: str, status: int) -> Exception:
    import httpx2
    from openai import APIStatusError

    request = httpx2.Request("POST", "http://provider.invalid/v1/chat/completions")
    return APIStatusError(message, response=httpx2.Response(status, request=request), body=None)


# Bug reported on 2026-08-19: a provider refusing the thinking effort in unexpected wording killed the turn instead of retrying without it
def test_rejection_wording_the_classifier_must_not_depend_on() -> None:
    from services.llm_service import _is_thinking_rejection
    exc = _api_error(
        "Unexpected reasoning effort high. "
        "Supported types are xhigh (default), medium, and low.",
        400,
    )
    assert _is_thinking_rejection(exc, {"reasoning_effort": "high"}) is True