import sqlite3

import pytest

from abilities.review_transcript import ReviewTranscriptAbility
from configs.channels.user import UserConfig
from contracts.constants.auth import MASTER_USER_ID
from contracts.params.review_transcript_params_bag import ReviewTranscriptParamsBag
from controllers.message_processor import MessageProcessor
from models.thread import Thread
from models.transcript import Transcript
from tests._tool_result_harness import built

pytestmark = pytest.mark.unit

_ANCHOR = "2026-04-07T14:30:00+00:00"


def _seed(channel: str, content: str, created_at: str, thread_id: int) -> None:
    Transcript(
        channel=channel, role="user", content=content,
        created_at=created_at, xml_migrated=1, thread_id=thread_id,
    ).save()


def _seed_window_rows(thread_id: int) -> None:
    _seed("user", "approved email draft", "2026-04-07 14:30:00", thread_id)
    _seed("subagent", "subagent task result", "2026-04-07 14:31:00", thread_id)
    _seed("user", "old unrelated chat", "2026-04-07 14:00:00", thread_id)
    _seed("other", "irrelevant channel row", "2026-04-07 14:32:00", thread_id)


# Bug reported on 2026-07-26: review_transcript returned an empty window for every anchor
def test_returns_only_user_rows_in_window_by_default(db: sqlite3.Connection) -> None:
    thread_id = Thread.ensure("user", 1, MASTER_USER_ID)
    _seed_window_rows(thread_id)

    mp = MessageProcessor(UserConfig(MASTER_USER_ID))
    result = ReviewTranscriptAbility(mp).run(
        built(ReviewTranscriptParamsBag.from_params({"date_time": _ANCHOR})),
    )

    assert result.status == "success"
    assert result.meta["count"] == 1
    assert isinstance(result.body, list)
    assert result.body[0]["content"] == "approved email draft"
    assert result.body[0]["channel"] == "user"
