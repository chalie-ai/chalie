from types import SimpleNamespace
from typing import cast

import pytest

pytestmark = pytest.mark.unit


def _ollama_response_with(*tool_names: str) -> dict[str, object]:
    return {
        'message': {
            'content': '',
            'tool_calls': [
                {'function': {'name': n, 'arguments': {}}} for n in tool_names
            ],
        }
    }


class TestOllamaToolCallIds:
    # Bug reported on 2026-05-31: the same tool called twice got one id, so the chat showed a duplicate entry and a spinner that never stopped
    def test_same_tool_across_responses_gets_unique_ids(self) -> None:
        from services.llm_clients.ollama import _parse_chat_response

        first = _parse_chat_response(_ollama_response_with('find_tools'), 'm')
        second = _parse_chat_response(_ollama_response_with('find_tools'), 'm')

        id_a = cast(list[dict[str, object]], first.tool_calls)[0]['id']
        id_b = cast(list[dict[str, object]], second.tool_calls)[0]['id']
        assert id_a != id_b, f"colliding ids across responses: {id_a!r}"

    # Bug reported on 2026-05-31: the same tool called twice got one id, so the chat showed a duplicate entry and a spinner that never stopped
    def test_same_tool_twice_in_one_response_unique(self) -> None:
        from services.llm_clients.ollama import _parse_chat_response

        resp = _parse_chat_response(
            _ollama_response_with('find_tools', 'find_tools'), 'm'
        )
        ids = [tc['id'] for tc in cast(list[dict[str, object]], resp.tool_calls)]
        assert len(set(ids)) == len(ids), f"duplicate ids in one response: {ids}"


class TestGeminiToolCallIds:
    # Bug reported on 2026-05-31: the same tool called twice got one id, so the chat showed a duplicate entry and a spinner that never stopped
    def test_same_tool_twice_gets_unique_ids(self) -> None:
        from services.llm_clients.gemini import _accumulate_part as _gemini_accumulate_part

        def make_part(name: str) -> object:
            return SimpleNamespace(
                text=None,
                function_call=SimpleNamespace(name=name, args={}),
            )

        tool_calls: list[dict[str, object]] = []
        thinking_parts: list[str] = []
        _gemini_accumulate_part(make_part('find_tools'), [], tool_calls, thinking_parts)
        _gemini_accumulate_part(make_part('find_tools'), [], tool_calls, thinking_parts)

        ids = [tc['id'] for tc in tool_calls]
        assert len(set(ids)) == len(ids), f"colliding gemini ids: {ids}"
