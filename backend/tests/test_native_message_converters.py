"""Unit tests: a reply goes back to the provider that sent it exactly as it
arrived, and to any other provider in the neutral fields.

A provider reuses its cached prefix only when the next request repeats the
previous one; a reply re-sent re-parsed or re-serialised — arguments re-dumped,
reasoning or a thinking signature left out — breaks that, and some providers
reject a tool call sent back without its signature. Each family's reply is
built here from the payload its SDK parses off the wire.
"""

from typing import TYPE_CHECKING, Callable, cast

import pytest

if TYPE_CHECKING:
    from services.llm_clients.gemini import _GenResponse
    from services.llm_clients.openai_compatible import _ChatMessage

pytestmark = pytest.mark.unit

_Msg = dict[str, object]

_CALL: _Msg = {"id": "call_1", "name": "read_file", "input": {"path": "a.txt"}}

_CONVERSATION: list[_Msg] = [
    {"role": "user", "content": "What is in a.txt?"},
    {"role": "assistant", "content": "Reading it.", "tool_calls": [_CALL]},
    {"role": "tool", "tool_call_id": "call_1", "name": "read_file", "content": "42"},
    {"role": "assistant", "content": "It holds 42."},
]


def _reply(provider: str, native: _Msg) -> _Msg:
    """A reply as the conversation holds it: neutral fields plus the copy received."""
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

    # Spacing json.dumps would never produce: a re-serialised copy would differ.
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


def test_gemini_reply_keeps_its_thought_signature() -> None:
    from google.genai import types

    from services.llm_clients.gemini import _gemini_convert_messages, _native_content

    signature = b"\x00\x9fsigned"
    wire = types.GenerateContentResponse.model_validate(
        {
            "candidates": [
                {
                    "content": {
                        "role": "model",
                        "parts": [
                            {"text": "The file holds the answer.", "thought": True},
                            {
                                "function_call": {
                                    "name": "read_file",
                                    "args": {"path": "a.txt"},
                                },
                                "thought_signature": signature,
                            },
                        ],
                    }
                }
            ]
        }
    )
    native = _native_content(cast("_GenResponse", wire))
    assert native is not None
    out = _gemini_convert_messages([_reply("gemini", native)])
    assert out == [
        {
            "role": "model",
            "parts": [
                {"text": "The file holds the answer.", "thought": True},
                {
                    "function_call": {"name": "read_file", "args": {"path": "a.txt"}},
                    "thought_signature": signature,
                },
            ],
        }
    ]
    # The request side reads these dicts as SDK content; the signature survives it.
    parts = types.Content.model_validate(out[0]).parts
    assert parts is not None and parts[1].thought_signature == signature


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


def _converters() -> dict[str, Callable[[list[_Msg]], list[_Msg]]]:
    from services.llm_clients.anthropic import _anthropic_convert_messages
    from services.llm_clients.gemini import _gemini_convert_messages
    from services.llm_clients.ollama import _ollama_convert_messages
    from services.llm_clients.openai_compatible import _openai_convert_messages

    return {
        "openai": _openai_convert_messages,
        "anthropic": _anthropic_convert_messages,
        "gemini": _gemini_convert_messages,
        "ollama": _ollama_convert_messages,
    }


@pytest.mark.parametrize("family", ["openai", "anthropic", "gemini", "ollama"])
def test_reply_from_another_family_is_sent_in_neutral_fields(family: str) -> None:
    convert = _converters()[family]
    foreign = {
        "provider": "openai" if family == "anthropic" else "anthropic",
        "message": {"role": "assistant"},
    }
    received = [
        {**msg, "native": foreign} if msg["role"] == "assistant" else msg
        for msg in _CONVERSATION
    ]
    assert convert(received) == convert(_CONVERSATION)


def test_neutral_conversation_converts_as_before() -> None:
    converters = _converters()
    assert converters["openai"](_CONVERSATION) == [
        {"role": "user", "content": "What is in a.txt?"},
        {
            "role": "assistant",
            "content": "Reading it.",
            "tool_calls": [
                {
                    "id": "call_1",
                    "type": "function",
                    "function": {"name": "read_file", "arguments": '{"path": "a.txt"}'},
                },
            ],
        },
        {"role": "tool", "tool_call_id": "call_1", "content": "42"},
        {"role": "assistant", "content": "It holds 42."},
    ]
    assert converters["anthropic"](_CONVERSATION) == [
        {"role": "user", "content": "What is in a.txt?"},
        {
            "role": "assistant",
            "content": [
                {"type": "text", "text": "Reading it."},
                {
                    "type": "tool_use",
                    "id": "call_1",
                    "name": "read_file",
                    "input": {"path": "a.txt"},
                },
            ],
        },
        {
            "role": "user",
            "content": [
                {"type": "tool_result", "tool_use_id": "call_1", "content": "42"}
            ],
        },
        {"role": "assistant", "content": "It holds 42."},
    ]
    assert converters["gemini"](_CONVERSATION) == [
        {"role": "user", "parts": [{"text": "What is in a.txt?"}]},
        {
            "role": "model",
            "parts": [
                {"text": "Reading it."},
                {"function_call": {"name": "read_file", "args": {"path": "a.txt"}}},
            ],
        },
        {
            "role": "user",
            "parts": [
                {
                    "function_response": {
                        "name": "read_file",
                        "response": {"content": "42"},
                    }
                }
            ],
        },
        {"role": "model", "parts": [{"text": "It holds 42."}]},
    ]
    assert converters["ollama"](_CONVERSATION) == [
        {"role": "user", "content": "What is in a.txt?"},
        {
            "role": "assistant",
            "content": "Reading it.",
            "tool_calls": [
                {"function": {"name": "read_file", "arguments": {"path": "a.txt"}}},
            ],
        },
        {"role": "tool", "content": "42"},
        {"role": "assistant", "content": "It holds 42."},
    ]


def test_gemini_answers_one_steps_calls_in_one_turn() -> None:
    from services.llm_clients.gemini import _gemini_convert_messages

    out = _gemini_convert_messages(
        [
            {
                "role": "tool",
                "tool_call_id": "call_1",
                "name": "read_file",
                "content": "42",
            },
            {
                "role": "tool",
                "tool_call_id": "call_2",
                "name": "list_dir",
                "content": "a.txt",
            },
        ]
    )
    assert out == [
        {
            "role": "user",
            "parts": [
                {
                    "function_response": {
                        "name": "read_file",
                        "response": {"content": "42"},
                    }
                },
                {
                    "function_response": {
                        "name": "list_dir",
                        "response": {"content": "a.txt"},
                    }
                },
            ],
        }
    ]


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
    # The conversation keeps its unmarked copy: the next request moves the mark on.
    assert "cache_control" not in cast(list[_Msg], results["content"])[-1]
