from typing import TYPE_CHECKING, cast

import pytest

if TYPE_CHECKING:
    from services.llm_clients.openai_compatible import _ChatMessage

pytestmark = pytest.mark.unit

_Msg = dict[str, object]

_CALL: _Msg = {"id": "call_1", "name": "read_file", "input": {"path": "a.txt"}}


def _reply(provider: str, native: _Msg) -> _Msg:
    return {
        "role": "assistant",
        "content": "Reading it.",
        "tool_calls": [_CALL],
        "native": {"provider": provider, "message": native},
    }


@pytest.mark.parametrize("reasoning_field", ["reasoning", "reasoning_content"])
def test_openai_reply_is_sent_back_as_received(reasoning_field: str) -> None:
    from openai.types.chat import ChatCompletionMessage

    from services.llm_clients.openai_compatible import (
        _native_message,
        _openai_convert_messages,
    )

    arguments = '{"path":"a.txt"}'
    wire = ChatCompletionMessage.model_validate(
        {
            "role": "assistant",
            "content": "Reading it.",
            reasoning_field: "The file holds the answer.",
            "tool_calls": [
                {
                    "id": "call_1",
                    "type": "function",
                    "function": {"name": "read_file", "arguments": arguments},
                }
            ],
        }
    )
    out = _openai_convert_messages(
        [_reply("openai", _native_message(cast("_ChatMessage", wire)))]
    )
    assert out == [
        {
            "role": "assistant",
            "content": "Reading it.",
            reasoning_field: "The file holds the answer.",
            "tool_calls": [
                {
                    "id": "call_1",
                    "type": "function",
                    "function": {"name": "read_file", "arguments": arguments},
                }
            ],
        }
    ]


def test_anthropic_reply_keeps_signed_and_redacted_thinking() -> None:
    from anthropic.types import Message

    from services.llm_clients.anthropic import (
        _anthropic_convert_messages,
        _native_message,
    )

    blocks: list[_Msg] = [
        {
            "type": "thinking",
            "thinking": "The file holds the answer.",
            "signature": "c2lnbmF0dXJl",
        },
        {"type": "redacted_thinking", "data": "ZW5jcnlwdGVk"},
        {"type": "text", "text": "Reading it.", "citations": None},
        {
            "type": "tool_use",
            "id": "call_1",
            "name": "read_file",
            "input": {"path": "a.txt"},
        },
    ]
    wire = Message.model_validate(
        {
            "id": "msg_1",
            "type": "message",
            "role": "assistant",
            "model": "claude",
            "stop_reason": "tool_use",
            "stop_sequence": None,
            "usage": {"input_tokens": 1, "output_tokens": 1},
            "content": blocks,
        }
    )
    out = _anthropic_convert_messages([_reply("anthropic", _native_message(wire))])
    assert out == [{"role": "assistant", "content": blocks}]


def test_ollama_reply_is_sent_back_as_received() -> None:
    from services.llm_clients.ollama import (
        _ollama_convert_messages,
        _parse_chat_response,
    )

    wire: _Msg = {
        "role": "assistant",
        "content": "Reading it.",
        "thinking": "The file holds the answer.",
        "tool_calls": [
            {
                "id": "call_1",
                "function": {
                    "index": 0,
                    "name": "read_file",
                    "arguments": {"path": "a.txt"},
                },
            }
        ],
    }
    reply = _parse_chat_response({"model": "m", "message": wire, "done": True}, "m")
    assert reply.tool_calls is not None and reply.tool_calls[0]["id"] == "call_1"
    assert reply.native is not None
    assert _ollama_convert_messages([_reply("ollama", reply.native)]) == [wire]


def test_anthropic_caches_through_the_last_block() -> None:
    from services.llm_clients.anthropic import _cache_last_block

    marker = {"type": "ephemeral"}
    assert _cache_last_block([{"role": "user", "content": "What is in a.txt?"}]) == [
        {
            "role": "user",
            "content": [
                {"type": "text", "text": "What is in a.txt?", "cache_control": marker}
            ],
        },
    ]
    reply: _Msg = {
        "role": "assistant",
        "content": [{"type": "text", "text": "Reading it."}],
    }
    results: _Msg = {
        "role": "user",
        "content": [
            {"type": "tool_result", "tool_use_id": "call_1", "content": "42"},
            {"type": "tool_result", "tool_use_id": "call_2", "content": "a.txt"},
        ],
    }
    out = _cache_last_block([reply, results])
    assert out == [
        reply,
        {
            "role": "user",
            "content": [
                {"type": "tool_result", "tool_use_id": "call_1", "content": "42"},
                {
                    "type": "tool_result",
                    "tool_use_id": "call_2",
                    "content": "a.txt",
                    "cache_control": marker,
                },
            ],
        },
    ]
    assert "cache_control" not in cast(list[_Msg], results["content"])[-1]
