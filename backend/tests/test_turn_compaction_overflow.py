from typing import cast
from unittest.mock import patch

import pytest

from abilities.turn_compaction import TurnCompaction, TurnCompactionConfig
from configs.channels.scheduled import ScheduledConfig
from controllers.message_processor import MessageProcessor
from exceptions import ContextLimit
from models.provider_response import ProviderResponse
from models.tool_call import ToolCall
from models.transcript import Transcript
from services.time_utils import utc_now
from tests.helpers import drain_background_turns

pytestmark = [pytest.mark.unit, pytest.mark.usefixtures("chat_provider")]

_FOLD_PROMPT = TurnCompactionConfig().system_prompt.splitlines()[0]


class _Provider:
    STREAMS = False

    def __init__(self) -> None:
        self.fold_bodies: list[str] = []

    def get_context_limit(self) -> int:
        return 131_072

    def wire(self, dto: object) -> object:
        return dto

    class TRANSPORT:
        def execute(self, client: "_Provider", wire: object) -> ProviderResponse:
            return client.send(wire)

    def send(self, dto: object) -> ProviderResponse:
        body = "\n".join(str(m.get("content") or "") for m in getattr(dto, "messages", None) or [])
        if _FOLD_PROMPT in str(getattr(dto, "system", "")):
            self.fold_bodies.append(body)
            if "STEP-1 " in body or "STEP-2 " in body:
                raise ContextLimit("request exceeds the context window")
            return ProviderResponse(text="I read the plan and the config.", model="m", tool_calls=None, tokens_input=None)
        return ProviderResponse(text="done", model="m", tool_calls=None, tokens_input=None)


# Bug reported on 2026-12-06: a subagent turn crashed when its own turn compaction request was refused as too long for the context window
def test_a_turn_compaction_refused_for_length_drops_its_oldest_steps_and_folds(db: object) -> None:
    channel, turn_id = "delegate:code_agent:229", 1
    uid = cast("int", Transcript(channel=channel, role="user", content="refactor the importer", turn_id=turn_id,
                                  settled=0, xml_migrated=1, deliberation_score=0.0).save().id)
    step = cast("int", Transcript(channel=channel, role="assistant", content="reading", turn_id=turn_id,
                                   settled=0, xml_migrated=1, deliberation_score=0.0).save().id)
    now = utc_now().isoformat()
    calls = [
        cast("int", ToolCall(transcript_id=step, tool_name="read", params="{}", result=f"STEP-{i} " + "x" * 400,
                             summary="", created_at=now, ended_at=now, state=ToolCall.DONE).save().id)
        for i in range(1, 5)
    ]
    mp = MessageProcessor(ScheduledConfig(), raw_input="refactor the importer")
    mp.channel, mp.turn_id, mp.uid = channel, turn_id, uid
    provider = _Provider()

    with patch("services.provider_service.build_client", return_value=provider):
        mp._recover_context(ContextLimit("request exceeds the context window", mp, window=131_072, measured=200_109))
        drain_background_turns()

    assert len(provider.fold_bodies) == 3
    assert "STEP-3 " in provider.fold_bodies[-1] and "STEP-4 " in provider.fold_bodies[-1]
    assert "STEP-1 " not in provider.fold_bodies[-1] and "STEP-2 " not in provider.fold_bodies[-1]
    folds = [call for call in mp.tool_call_service.by_exchange() if call.tool_name == TurnCompaction.NAME]
    assert len(folds) == 1 and folds[0].state == ToolCall.DONE
    assert "I read the plan and the config." in folds[0].result
    assert cast("int", folds[0].id) > max(calls)
