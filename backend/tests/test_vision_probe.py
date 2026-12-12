import logging
import threading
import time
from typing import Callable, Dict, List, Optional, Tuple
from unittest.mock import patch

import pytest

from services import vision_probe
from services.vision_probe import PASS_MINIMUM, PROBE_QUESTIONS, normalise_answer, score_answers

pytestmark = pytest.mark.unit

_SEND = "services.vision_service.send_images_with_config"
_PROVIDER: Dict[str, object] = {"platform": "ollama", "model": "llava", "name": "probe-under-test"}

_ALL_CORRECT: List[str] = ["No", "Yes", "4", "Count the blue as red", "3"]

_PROMPTS: List[str] = [prompt for prompt, _ in PROBE_QUESTIONS]


def _send_reply(
    replies: List[str],
) -> Callable[[Dict[str, object], List[Tuple[bytes, str]], str], Optional[str]]:
    by_prompt = dict(zip(_PROMPTS, replies))

    def fake(config: Dict[str, object], images: List[Tuple[bytes, str]], prompt: str,
             **kwargs: object) -> Optional[str]:
        return by_prompt[prompt]

    return fake


def test_probe_prompts_are_distinct() -> None:
    assert len(set(_PROMPTS)) == len(PROBE_QUESTIONS)


def test_formatting_around_a_bare_answer_is_ignored() -> None:
    assert normalise_answer(' "No." ') == "no"
    assert normalise_answer("**Four**\n") == "four"
    assert normalise_answer('"Count the blue as red."') == "count the blue as red"
    assert normalise_answer("4.0") == "4"
    assert normalise_answer("10.00") == "10"
    assert normalise_answer("4.5") != "4"
    assert score_answers([' "No." ', "YES", "4.", '"Count the blue as red"', "**3**"]) == [True] * 5


def test_prose_around_an_answer_is_wrong() -> None:
    replies = ["No, yellow is not present.", *_ALL_CORRECT[1:]]
    assert score_answers(replies) == [False, True, True, True, True]


def test_missing_replies_are_wrong_answers_not_errors() -> None:
    assert score_answers([None, "", "4", "Count the blue as red", "3"]) == [False, False, True, True, True]


def test_reply_count_must_match_question_count() -> None:
    with pytest.raises(ValueError):
        score_answers(["No"])


def test_minimum_correct_answers_pass_and_every_question_is_asked_with_the_image() -> None:
    replies = ["No", "Yes", "4", "nothing to read", "7"]
    assert sum(score_answers(replies)) == PASS_MINIMUM
    with patch(_SEND, side_effect=_send_reply(replies)) as send:
        assert vision_probe.probe_provider(_PROVIDER) is True
    assert {call.args[2] for call in send.call_args_list} == set(_PROMPTS)
    images = {image for call in send.call_args_list for image in call.args[1]}
    assert len(images) == 1
    data, mime_type = next(iter(images))
    assert mime_type == "image/png"
    assert data[:8] == b"\x89PNG\r\n\x1a\n"


def test_one_short_of_the_minimum_fails() -> None:
    replies = ["No", "Yes", "5", "nothing to read", "7"]
    assert sum(score_answers(replies)) == PASS_MINIMUM - 1
    with patch(_SEND, side_effect=_send_reply(replies)):
        assert vision_probe.probe_provider(_PROVIDER) is False


def test_questions_are_asked_concurrently() -> None:
    barrier = threading.Barrier(len(PROBE_QUESTIONS), timeout=30)
    by_prompt = dict(zip(_PROMPTS, _ALL_CORRECT))

    def fake(config: Dict[str, object], images: List[Tuple[bytes, str]], prompt: str,
             **kwargs: object) -> Optional[str]:
        barrier.wait()
        return by_prompt[prompt]

    with patch(_SEND, side_effect=fake) as send:
        assert vision_probe.probe_provider(_PROVIDER) is True
    assert send.call_count == len(PROBE_QUESTIONS)


def test_each_answer_is_logged_as_it_arrives(caplog: pytest.LogCaptureFixture) -> None:
    caplog.set_level(logging.INFO, logger="services.vision_probe")
    by_prompt = dict(zip(_PROMPTS, _ALL_CORRECT))
    held_prompt = _PROMPTS[0]
    gate = threading.Event()

    def fake(config: Dict[str, object], images: List[Tuple[bytes, str]], prompt: str,
             **kwargs: object) -> Optional[str]:
        if prompt == held_prompt:
            gate.wait(timeout=10)
        return by_prompt[prompt]

    def run_probe() -> None:
        vision_probe.probe_provider(_PROVIDER)

    worker = threading.Thread(target=run_probe)
    with patch(_SEND, side_effect=fake):
        worker.start()
        try:
            deadline = time.monotonic() + 5
            while time.monotonic() < deadline:
                messages = [record.message for record in caplog.records]
                if all(
                    any(f"q{number} correct=" in message for message in messages)
                    for number in (2, 3, 4, 5)
                ):
                    break
                time.sleep(0.01)
            messages = [record.message for record in caplog.records]
            assert all(
                any(f"q{number} correct=" in message for message in messages)
                for number in (2, 3, 4, 5)
            ), "the four unheld answers must be logged before the held reply is released"
        finally:
            gate.set()
            worker.join(timeout=10)
        assert not worker.is_alive()
        messages = [record.message for record in caplog.records]
        assert any("correct=5/5 pass=True" in message for message in messages)


def test_send_failure_is_a_fail_not_an_exception() -> None:
    with patch(_SEND, return_value=None):
        assert vision_probe.probe_provider(_PROVIDER) is False


def test_exception_inside_the_probe_is_a_fail() -> None:
    with patch(_SEND, side_effect=RuntimeError("boom")):
        assert vision_probe.probe_provider(_PROVIDER) is False


def test_one_raising_send_still_logs_the_other_answers(caplog: pytest.LogCaptureFixture) -> None:
    caplog.set_level(logging.INFO, logger="services.vision_probe")
    by_prompt = dict(zip(_PROMPTS, _ALL_CORRECT))
    raising_prompt = _PROMPTS[0]

    def fake(config: Dict[str, object], images: List[Tuple[bytes, str]], prompt: str,
             **kwargs: object) -> Optional[str]:
        if prompt == raising_prompt:
            raise RuntimeError("boom")
        time.sleep(0.05)
        return by_prompt[prompt]

    with patch(_SEND, side_effect=fake):
        assert vision_probe.probe_provider(_PROVIDER) is False
    messages = [record.message for record in caplog.records]
    assert any("q1 raised: boom" in message for message in messages)
    for number in (2, 3, 4, 5):
        assert any(f"q{number} correct=True" in message for message in messages)
    assert not any("pass=" in message for message in messages)
