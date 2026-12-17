from __future__ import annotations

import json
import sqlite3
import threading
import time
from typing import cast

import pytest
from flask import Flask
from flask.testing import FlaskClient

from abilities.question import QuestionAbility
from api import create_app
from configs.channels.user import UserConfig
from contracts.constants.auth import MASTER_USER_ID
from controllers.message_processor import MessageProcessor
from services.ask_user import AskUser
from tests._browser_live import signed_in
from tests._delegates import WAIT_S
from tests._tool_result_harness import body, head

pytestmark = pytest.mark.unit

_RAW_PARAMS: dict[str, object] = {
    "question": "Which database should <b>Side Project</b> use?",
    "answers": [
        {"label": "<b>PostgreSQL</b>", "description": "<i>Big</i> &amp; strong"},
        {"label": "SQLite"},
    ],
}
_QUESTION = "Which database should Side Project use?"
_ANSWERS = [
    {"label": "PostgreSQL", "description": "Big & strong"},
    {"label": "SQLite", "description": ""},
]
_PICK = "PostgreSQL"
_POLL_S = 0.05


@pytest.fixture
def app(db: sqlite3.Connection) -> Flask:
    built = create_app()
    built.config["TESTING"] = True
    return built


def _listing(client: FlaskClient) -> list[dict[str, object]]:
    response = client.get("/api/asks/open")
    assert response.status_code == 200, response.data
    return cast(
        "list[dict[str, object]]", cast("dict[str, object]", response.get_json())["result"]
    )


def _asked(client: FlaskClient) -> dict[str, object]:
    deadline = time.monotonic() + WAIT_S
    while time.monotonic() < deadline:
        questions = [ask for ask in _listing(client) if ask["kind"] == "question"]
        if questions:
            return questions[0]
        time.sleep(_POLL_S)
    raise AssertionError(f"no question ask opened within {WAIT_S:.0f}s: {_listing(client)}")


# Bug reported on 2026-12-06: a question Chalie asked showed raw HTML tags in its text
def test_the_question_a_run_asks_is_listed_and_answered_as_plain_text(app: Flask) -> None:
    client, _token = signed_in(app)
    run = MessageProcessor(UserConfig(MASTER_USER_ID), raw_input="which database should the side project use?")
    run.active_tools = list(run.config.always_available or [])
    results: list[str] = []

    thread = threading.Thread(
        target=lambda: results.append(
            run.dispatch_service.dispatch_model_call(QuestionAbility.NAME, _RAW_PARAMS)
        ),
        name="question-run",
        daemon=True,
    )
    thread.start()
    try:
        ask = _asked(client)
        data = cast("dict[str, object]", ask["data"])
        assert data["question"] == _QUESTION, data
        assert data["answers"] == _ANSWERS, data

        answered = client.post(
            f"/api/asks/reply/{ask['ask_id']}", json={"value": {"labels": [_PICK]}}
        )
        assert answered.status_code == 204, answered.data
    finally:
        for left in AskUser.open_asks():
            AskUser.cancel(left.ask_id)
        thread.join(timeout=WAIT_S)

    assert not thread.is_alive(), "the ability never returned from its question"
    assert len(results) == 1, results
    assert head(results[0], QuestionAbility.NAME) == f"[{QuestionAbility.NAME}(status=success)]"
    assert json.loads(body(results[0], QuestionAbility.NAME)) == {"answer": _PICK}
    assert _listing(client) == []
