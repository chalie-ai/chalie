from __future__ import annotations

from dataclasses import dataclass
from typing import Self

from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.param_bag import ParamBag
from services.ask_user import QuestionAnswer
from services.markup import extract_plaintext


@dataclass(frozen=True, slots=True)
class QuestionParamsBag(ParamBag):
    """``question`` — the question, required. ``answers`` — 2 to 4 answers, each a
    label (required, unique) and an optional description. ``multi_select`` — default False."""

    question: str
    answers: tuple[QuestionAnswer, ...]
    multi_select: bool

    @classmethod
    def from_params(cls, params: dict[str, object]) -> Self | ToolResult:
        question = cls.require_str(params, Keys.question)
        if isinstance(question, ToolResult):
            return question
        question = extract_plaintext(question)
        if not question:
            return cls._missing(params, Keys.question)
        answers = cls._answers(params)
        if isinstance(answers, ToolResult):
            return answers
        multi_select = cls.bool_default(params, Keys.multi_select, default=False)
        if isinstance(multi_select, ToolResult):
            return multi_select
        return cls(question=question, answers=answers, multi_select=multi_select)

    @classmethod
    def _answers(cls, params: dict[str, object]) -> tuple[QuestionAnswer, ...] | ToolResult:
        raw = params.get(Keys.answers)
        if raw is None:
            return cls._missing(params, Keys.answers)
        if not isinstance(raw, list) or not 2 <= len(raw) <= 4:
            return ToolResult.err(
                "'answers' must list 2 to 4 answers.",
                code="invalid-param",
                hint="pass 'answers' as a list of 2 to 4 {\"label\": ..., \"description\": ...} objects.",
            )
        answers: list[QuestionAnswer] = []
        for i, item in enumerate(raw):
            answer = cls._answer(i, item)
            if isinstance(answer, ToolResult):
                return answer
            if any(seen.label == answer.label for seen in answers):
                return ToolResult.err(
                    f"'answers' has the label '{answer.label}' twice.",
                    code="invalid-param",
                    hint="give each answer a different label.",
                )
            answers.append(answer)
        return tuple(answers)

    @staticmethod
    def _answer(i: int, item: object) -> QuestionAnswer | ToolResult:
        fields = item if isinstance(item, dict) else {}
        label = fields.get(Keys.label)
        label = extract_plaintext(label) if isinstance(label, str) else ""
        if not label:
            return ToolResult.err(
                f"'answers' item at index {i} needs a 'label'.",
                code="invalid-param",
                hint="give each answer a non-empty 'label' string.",
            )
        description = fields.get(Keys.description)
        if description is not None and not isinstance(description, str):
            return ToolResult.err(
                f"'answers' item at index {i}: 'description' must be text.",
                code="invalid-param",
                hint="pass 'description' as a string, or leave it out.",
            )
        return QuestionAnswer(label=label, description=extract_plaintext(description or ""))
