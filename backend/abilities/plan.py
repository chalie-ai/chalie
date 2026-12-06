"""Plan — the to-do list the agent keeps while it works one message.

Each message gets one plan, stored against its input transcript row
(``mp.uid``): ``create`` writes 1 to 10 tasks, replacing any plan the message
already has, ``add`` appends tasks for work the plan missed (a message joined
mid-work, a finding), ``update`` moves one task's status, ``advance`` finishes
one task and starts the next, and ``read`` returns the plan as it
stands. The prompt never shows the plan: every other action answers with a
short acknowledgement, which stays in the turn's messages, and ``read`` is the
one display of state. The chat's plan card reads the stored tasks when the
call lands, so every action reaches it the same way.
"""

from __future__ import annotations

from typing import TYPE_CHECKING, ClassVar

from abilities._ability import Ability
from abilities._result import ToolResult
from configs.enums.param_key import Keys
from configs.enums.plan_task_status import PlanTaskStatus
from contracts.params.param_bag import ParamBag
from contracts.params.plan_params_bag import (
    MAX_PLAN_TASKS,
    PlanAddParams,
    PlanAdvanceParams,
    PlanCreateParams,
    PlanParamsBag,
    PlanReadParams,
    PlanTaskDraft,
    PlanUpdateParams,
)
from models.plan_task import PlanTask
from services.database import Database

if TYPE_CHECKING:
    from services.processor_config import ProcessorConfig


def plans(config: ProcessorConfig) -> bool:
    """Whether a turn on ``config`` plans its message — the ``plan`` tool, the
    instruction to use it in its system prompt, the plan read back after a
    compaction and the nudge to finish an open plan. The one rule the processor
    and the prompt builder both read.
    Each kind of turn declares it in code by pinning ``plan`` among its ready
    tools: the person's chat, an outside agent's message, a subagent's own
    turn and a scheduled task do; housekeeping turns do not."""
    return PlanAbility.NAME in config.always_available


class PlanAbility(Ability[PlanParamsBag]):
    DISCOVERABLE: ClassVar[bool] = False
    NAME: ClassVar[str] = "plan"

    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {
        "create": (Keys.tasks,),
        "add": (Keys.tasks,),
        "update": (Keys.task, Keys.status),
        "advance": (Keys.task,),
        "read": (),
    }
    PARAMS: ClassVar[type[ParamBag] | None] = PlanParamsBag

    def get_summary(self) -> str:
        return (
            "Your to-do list for the current message. action='create' writes the "
            f"plan: 1 to {MAX_PLAN_TASKS} tasks in order, each a short `title` "
            "and the specific `task` to perform, and a `status` when it is not todo; "
            "a second create replaces the plan. action='add' appends tasks for work "
            "the plan missed. action='update' sets one task's `status` by its "
            "number: in_progress when you start it, done when finished, cancelled "
            "when it is no longer needed. action='advance' marks task `task` done and "
            "starts the next one still to do. action='read' returns the plan as it "
            "stands."
        )

    def get_examples(self) -> list[str]:
        return [
            "plan the steps to answer this message",
            "make a to-do list before starting the work",
            "mark task 1 as in progress",
            "mark task 2 as done",
            "cancel task 3, it is no longer needed",
            "add a task to reply to the follow-up question",
            "finish the current task and start the next one",
            "replace the plan with a new one",
            "show the current plan",
        ]

    def get_search_tooltip(self) -> str:
        return "to-do list for the current message"

    _TASKS_SCHEMA: ClassVar[dict[str, object]] = {
        "type": "array",
        "items": {
            "type": "object",
            "properties": {
                Keys.title_: {"type": "string", "description": "A few words naming the task."},
                Keys.task: {"type": "string", "description": "The specific work to perform."},
                Keys.status: {
                    "type": "string",
                    "enum": [status.value for status in PlanTaskStatus],
                    "description": "The task's status; todo when left out.",
                },
            },
            "required": [Keys.title_, Keys.task],
        },
    }

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.action: {"type": "string", "enum": ["create", "add", "update", "advance", "read"]},
            Keys.tasks: {**_TASKS_SCHEMA, "description": "create / add: the tasks, in order."},
            Keys.task: {"type": "integer", "minimum": 1, "description": "update / advance: the task's number."},
            Keys.status: {
                "type": "string",
                "enum": [status.value for status in PlanTaskStatus],
                "description": "update: the task's new status.",
            },
        },
        "required": [Keys.action],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: PlanParamsBag) -> ToolResult:
        message_id = self._message_id()
        with Database.transaction():
            if isinstance(params, PlanCreateParams):
                return self._create(message_id, params.tasks)
            if isinstance(params, PlanAddParams):
                return self._add(message_id, params.tasks)
            if isinstance(params, PlanUpdateParams):
                return self._update(message_id, params)
            if isinstance(params, PlanAdvanceParams):
                return self._advance(message_id, params.task)
            if isinstance(params, PlanReadParams):
                return self._read(message_id)
        raise TypeError(f"{self.NAME}.run() got an unrouted bag: {type(params).__name__}")

    def _message_id(self) -> int:
        """The input transcript row the plan belongs to. Only configs with an
        input row pin this tool, so a missing one is a wiring bug — fail loud."""
        uid = self.mp.uid if self.mp is not None else None
        if uid is None:
            raise RuntimeError(f"{self.NAME} requires a bound MessageProcessor with an input row")
        return uid

    @staticmethod
    def _no_plan() -> ToolResult:
        return ToolResult.err(
            "This message has no plan yet.",
            code="no-plan",
            hint="create the plan first with action 'create'.",
        )

    @staticmethod
    def _create(message_id: int, drafts: list[PlanTaskDraft]) -> ToolResult:
        replaced = PlanTask.filter("transcript_id", message_id).delete() > 0
        PlanAbility._insert(message_id, 1, drafts)
        return ToolResult.ok(f"Plan {'replaced' if replaced else 'saved'}: {len(drafts)} tasks.")

    @staticmethod
    def _add(message_id: int, drafts: list[PlanTaskDraft]) -> ToolResult:
        first = PlanTask.next_position(message_id)
        if first == 1:
            return PlanAbility._no_plan()
        PlanAbility._insert(message_id, first, drafts)
        last = first + len(drafts) - 1
        return ToolResult.ok(f"Added task {first}." if first == last else f"Added tasks {first}–{last}.")

    @staticmethod
    def _unknown_task(message_id: int, number: int) -> ToolResult:
        numbers = tuple(str(task.position) for task in PlanTask.for_transcript(message_id))
        return ToolResult.err(
            f"There is no task {number}.",
            code="unknown-task",
            hint="create the plan first with action 'create'." if not numbers else None,
            valid=numbers,
        )

    @staticmethod
    def _update(message_id: int, params: PlanUpdateParams) -> ToolResult:
        row = PlanTask.at(message_id, params.task)
        if row is None:
            return PlanAbility._unknown_task(message_id, params.task)
        row.status = params.status.value
        row.save()
        return ToolResult.ok(f"Task {params.task} is {params.status.value}.")

    @staticmethod
    def _advance(message_id: int, number: int) -> ToolResult:
        tasks = PlanTask.for_transcript(message_id)
        if not tasks:
            return PlanAbility._no_plan()
        finished = next((task for task in tasks if task.position == number), None)
        if finished is None:
            return PlanAbility._unknown_task(message_id, number)
        finished.status = PlanTaskStatus.DONE.value
        finished.save()
        said = f"Task {number} is done; "
        upcoming = next((task for task in tasks if task.status == PlanTaskStatus.TODO.value), None)
        if upcoming is None:
            return ToolResult.ok(said + "all tasks are finished.")
        upcoming.status = PlanTaskStatus.IN_PROGRESS.value
        upcoming.save()
        return ToolResult.ok(said + f"task {upcoming.position} is in_progress.")

    @staticmethod
    def _read(message_id: int) -> ToolResult:
        tasks = PlanTask.for_transcript(message_id)
        if not tasks:
            return PlanAbility._no_plan()
        return ToolResult.ok("\n".join(f"{task.position}. [{task.status}] {task.title}: {task.task}" for task in tasks))

    @staticmethod
    def _insert(message_id: int, first: int, drafts: list[PlanTaskDraft]) -> None:
        for position, draft in enumerate(drafts, start=first):
            PlanTask(
                transcript_id=message_id,
                position=position,
                title=draft.title,
                task=draft.task,
                status=draft.status.value,
            ).save()
