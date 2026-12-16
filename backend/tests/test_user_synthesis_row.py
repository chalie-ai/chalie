import sqlite3

import pytest

from contracts.constants.auth import MASTER_USER_ID
from models.user_synthesis import UserSynthesisRow

pytestmark = pytest.mark.unit


class TestWriteAndLatest:

    def test_two_writes_yield_versions_1_and_2(self, db: sqlite3.Connection) -> None:
        UserSynthesisRow.write(MASTER_USER_ID, "first body")
        UserSynthesisRow.write(MASTER_USER_ID, "second body")

        rows = UserSynthesisRow.order_by("id ASC").get()
        assert len(rows) == 2
        assert rows[0].version == 1
        assert rows[0].content == "first body"
        assert rows[1].version == 2
        assert rows[1].content == "second body"

    def test_latest_is_second_row_after_two_writes(self, db: sqlite3.Connection) -> None:
        UserSynthesisRow.write(MASTER_USER_ID, "first body")
        UserSynthesisRow.write(MASTER_USER_ID, "second body")

        row = UserSynthesisRow.latest(MASTER_USER_ID)
        assert row is not None
        assert row.content == "second body"

    def test_latest_content_returns_second_body(self, db: sqlite3.Connection) -> None:
        UserSynthesisRow.write(MASTER_USER_ID, "first body")
        UserSynthesisRow.write(MASTER_USER_ID, "second body")

        assert UserSynthesisRow.latest_content(MASTER_USER_ID) == "second body"


class TestEmptyTable:

    def test_latest_returns_none_when_empty(self, db: sqlite3.Connection) -> None:
        assert UserSynthesisRow.latest(MASTER_USER_ID) is None

    def test_latest_content_returns_empty_string_when_empty(self, db: sqlite3.Connection) -> None:
        assert UserSynthesisRow.latest_content(MASTER_USER_ID) == ""
