from pathlib import Path
from typing import cast

import pytest

from abilities.write_file import WriteFileAbility
from configs.channels.scheduled import ScheduledConfig
from configs.enums.param_key import Keys
from contracts.constants.auth import MASTER_USER_ID
from contracts.params.write_file_params_bag import WriteFileParamsBag
from controllers.message_processor import MessageProcessor
from models.transcript import Transcript
from tests._tool_result_harness import built

pytestmark = pytest.mark.unit


# Bug reported on 2026-12-06: write_file refused to overwrite an existing empty file because it could not be read first
def test_write_file_overwrites_an_existing_empty_file_without_a_read(db: object, tmp_path: Path) -> None:
    channel, turn_id = "delegate:code_agent:1", 1
    uid = cast("int", Transcript(channel=channel, role="user", content="write the routes", turn_id=turn_id,
                                  settled=0, xml_migrated=1, deliberation_score=0.0).save().id)
    mp = MessageProcessor(ScheduledConfig(MASTER_USER_ID), raw_input="write the routes")
    mp.channel, mp.turn_id, mp.uid = channel, turn_id, uid
    target = tmp_path / "routes.rs"
    target.touch()

    result = WriteFileAbility(mp).run(built(WriteFileParamsBag.from_params(
        {Keys.path: str(target), Keys.contents: "pub fn routes() {}\n"})))

    assert result.status == "success", result.body
    assert target.read_text() == "pub fn routes() {}\n"
