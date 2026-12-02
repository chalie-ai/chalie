"""Feature tests: the ``plan`` tool's actions, the instruction to use it, and
the plan read back after a compaction.

* ``create`` saves a plan and a second ``create`` replaces it, each task
  carrying its own status when given one; a refused create leaves the plan as
  it was.
* ``advance`` finishes the task it names and starts the next in one call,
  says when every task is finished, and a plan longer than the loop guard's
  limit is driven to the end by ``advance`` alone.
* ``read`` returns the plan as it stands; ``read``, ``advance`` and ``add``
  on a message with no plan say so.
* A config that pins ``plan`` is told in its system prompt to plan first, and
  to load its tools in the same step when it also pins ``find_tools``; the
  user message never carries the plan.
* After a compaction the plan is read back, so the rebuilt trail shows it.

Real ``MessageProcessor`` turns opened through the production writes, the real
plan ability through real dispatch, the real ``plan_tasks``, ``tool_calls`` and
``transcript`` tables and the real ``PromptService``, against the real migrated
SQLite database. No provider is called.
"""

from __future__ import annotations

import sqlite3
from typing import cast

import pytest

from abilities.find_tools import FindToolsAbility
from abilities.plan import PlanAbility
from configs.channels.code_agent import CodeAgentConfig
from configs.channels.user import UserConfig
from configs.enums.param_key import Keys
from configs.enums.policy_channel import PolicyChannel
from controllers.message_processor import MessageProcessor
from models.plan_task import PlanTask
from models.tool_call import ToolCall
from services.processor_config import ProcessorConfig
from tests.helpers import make_stub_config

pytestmark = pytest.mark.unit

_PLAN_FIRST = (
    "When the user asks you to perform a multi-step process always use the "
    f"`{PlanAbility.NAME}` tool first and make a plan on how you'll be tackling the work."
)
_LOAD_WITH_PLAN = (
    f"Load all the tools you may need via `{FindToolsAbility.NAME}` in the same step "
    f"when you submit the `{PlanAbility.NAME}`."
)
_KEEP_PLAN_CURRENT = (
    "The plan keeps the user informed about your progress so make sure to keep "
    "each plan item updated to its current state whenever a plan item is "
    "completed, in progress or cancelled. Update the plan in the same step as "
    "the work it reports on, never in a step of its own."
)


def _turn(config: ProcessorConfig | None = None) -> MessageProcessor:
    """A real turn opened through the production writes ``begin()`` makes —
    turn id, anchoring input row, execution row — minus the drive thread."""
    mp = MessageProcessor(
        config or UserConfig(), raw_input="Book me a table for Friday."
    )  # inert (I2)
    mp.turn_id = mp.transcript_service.allocate_turn()
    mp.uid = mp.transcript_service.append_input(mp.raw_input)
    mp.current_transcript_id = mp.uid
    assert mp.turn_execution_service.open() is not None
    return mp


def _plan(mp: MessageProcessor, action: str, **params: object) -> str:
    """One plan call through real dispatch: what the model is shown."""
    return mp.dispatch_service.dispatch(
        PlanAbility.NAME, {Keys.action: action, **params}
    )


def _ok(text: str) -> str:
    """A successful plan call as the model is shown it."""
    return f"[{PlanAbility.NAME}(status=success)]\n{text}\n[end:{PlanAbility.NAME}]"


def _task(title: str, task: str, status: str | None = None) -> dict[str, str]:
    return {"title": title, "task": task} | ({"status": status} if status else {})


def _rows(mp: MessageProcessor) -> list[tuple[int, str, str]]:
    return [
        (t.position, t.title, t.status)
        for t in PlanTask.for_transcript(cast("int", mp.uid))
    ]


_THREE = [
    _task("Find a place", "Search for restaurants near the office"),
    _task("Book it", "Reserve a table for two on Friday"),
    _task("Confirm", "Tell the user the booking details"),
]


def test_a_second_create_replaces_the_plan_with_the_statuses_it_gives(
    db: sqlite3.Connection,
) -> None:
    mp = _turn()
    assert _plan(mp, "create", tasks=_THREE[:2]) == _ok("Plan saved: 2 tasks.")
    assert _rows(mp) == [(1, "Find a place", "todo"), (2, "Book it", "todo")]

    replacement = [
        _task("Find a place", "Search for restaurants near the office", "done"),
        _task("Check the menu", "Make sure it has vegetarian dishes", "in-progress"),
        *_THREE[1:],
    ]
    assert _plan(mp, "create", tasks=replacement) == _ok("Plan replaced: 4 tasks.")
    expected = [
        (1, "Find a place", "done"),
        (2, "Check the menu", "in_progress"),
        (3, "Book it", "todo"),
        (4, "Confirm", "todo"),
    ]
    assert _rows(mp) == expected
    # The chat's plan card reads tasks in id order: a replaced plan still
    # rises with its positions.
    assert [
        (t.position, t.title, t.status)
        for t in PlanTask.for_transcripts([cast("int", mp.uid)])
    ] == expected


def test_a_create_with_an_unknown_status_is_refused_and_the_plan_stays(
    db: sqlite3.Connection,
) -> None:
    mp = _turn()
    _plan(mp, "create", tasks=_THREE)
    shown = _plan(mp, "create", tasks=[_task("Book it", "Reserve a table", "finished")])
    assert (
        "invalid-status" in shown
        and "Task 1 has an unknown status: 'finished'." in shown
    )
    assert _rows(mp) == [
        (1, "Find a place", "todo"),
        (2, "Book it", "todo"),
        (3, "Confirm", "todo"),
    ]


def test_advance_finishes_the_task_it_names_and_starts_the_next(
    db: sqlite3.Connection,
) -> None:
    mp = _turn()
    _plan(mp, "create", tasks=_THREE)
    _plan(mp, "update", task=1, status="in_progress")

    assert _plan(mp, "advance", task=1) == _ok("Task 1 is done; task 2 is in_progress.")
    _plan(mp, "update", task=3, status="cancelled")
    assert _plan(mp, "advance", task=2) == _ok("Task 2 is done; all tasks are finished.")
    assert _rows(mp) == [
        (1, "Find a place", "done"),
        (2, "Book it", "done"),
        (3, "Confirm", "cancelled"),
    ]


def test_advance_drives_a_long_plan_to_the_end_without_tripping_the_loop_guard(
    db: sqlite3.Connection,
) -> None:
    mp = _turn()
    tasks = [_task(f"Step {n}", f"Do part {n} of the work") for n in range(1, 8)]
    _plan(mp, "create", tasks=tasks)
    _plan(mp, "update", task=1, status="in_progress")

    for number in range(1, 8):
        mp._guard_runaway("", [{"name": PlanAbility.NAME, "input": {Keys.action: "advance", Keys.task: number}}])
        shown = _plan(mp, "advance", task=number)
        assert "[loop-guard]" not in shown
    assert shown == _ok("Task 7 is done; all tasks are finished.")
    assert {status for _, _, status in _rows(mp)} == {"done"}


def test_an_answer_that_advances_the_last_task_closes_the_plan(
    db: sqlite3.Connection,
) -> None:
    mp = _turn()
    _plan(mp, "create", tasks=_THREE)
    _plan(mp, "advance", task=1)
    _plan(mp, "advance", task=2)

    def advance(task: int) -> list[dict[str, object]]:
        return [{"name": PlanAbility.NAME, "input": {Keys.action: "advance", Keys.task: task}}]

    assert not mp._closes_plan("Booked for Friday.", advance(2)), "task 3 is still open"
    _plan(mp, "advance", task=3)
    assert mp._closes_plan("Booked for Friday.", advance(3))
    assert not mp._closes_plan("", advance(3)), "no answer written"
    assert not mp._closes_plan(
        "Booked for Friday.",
        [*advance(3), {"name": FindToolsAbility.NAME, "input": {}}],
    ), "a call other than the plan's is work still to read"


def test_read_returns_the_plan_as_it_stands(db: sqlite3.Connection) -> None:
    mp = _turn()
    _plan(mp, "create", tasks=_THREE)
    _plan(mp, "advance", task=1)
    assert _plan(mp, "read") == _ok(
        "1. [done] Find a place: Search for restaurants near the office\n"
        "2. [in_progress] Book it: Reserve a table for two on Friday\n"
        "3. [todo] Confirm: Tell the user the booking details"
    )


@pytest.mark.parametrize("action", ["read", "advance", "add"])
def test_an_action_on_a_message_with_no_plan_says_there_is_none(
    db: sqlite3.Connection, action: str
) -> None:
    mp = _turn()
    extras: dict[str, dict[str, object]] = {"add": {Keys.tasks: _THREE}, "advance": {Keys.task: 1}}
    extra = extras.get(action, {})
    shown = _plan(mp, action, **extra)
    assert "no-plan" in shown and "This message has no plan yet." in shown
    assert _rows(mp) == []


def test_a_config_that_plans_is_told_to_plan_first(db: sqlite3.Connection) -> None:
    chat = _turn().prompt_service.system_prompt()
    assert f"{_PLAN_FIRST} {_LOAD_WITH_PLAN} {_KEEP_PLAN_CURRENT}" in chat

    # A subagent that plans but loads no tools is not told to load them.
    coder = _turn(CodeAgentConfig(PolicyChannel.CHAT)).prompt_service.system_prompt()
    assert f"{_PLAN_FIRST} {_KEEP_PLAN_CURRENT}" in coder
    assert FindToolsAbility.NAME not in coder

    housekeeping = _turn(
        make_stub_config(channel="delegate:anything")
    ).prompt_service.system_prompt()
    assert _PLAN_FIRST not in housekeeping


def test_after_a_compaction_the_plan_is_read_back_into_the_trail(
    db: sqlite3.Connection,
) -> None:
    mp = _turn()
    mp._read_plan_back()
    assert ToolCall.by_transcript(cast("int", mp.uid)) == [], (
        "no plan, nothing to read back"
    )

    _plan(mp, "create", tasks=_THREE)
    _plan(mp, "update", task=1, status="in_progress")
    before = mp.prompt_service.user_prompt()
    assert "[in_progress] Find a place" not in before, (
        "the user message never carries the plan"
    )

    mp._read_plan_back()
    read = ToolCall.by_transcript(cast("int", mp.uid))[-1]
    assert (read.tool_name, read.result) == (PlanAbility.NAME, _plan(mp, "read"))
    assert (
        "1. [in_progress] Find a place: Search for restaurants near the office"
        in mp.prompt_service.user_prompt()
    )
