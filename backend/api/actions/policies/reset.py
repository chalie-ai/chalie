from typing import ClassVar

from api.action import Action
from api.request import Request
from flask.typing import ResponseReturnValue

from services.policy_manager import PolicyManager


class ResetAction(Action):
    """Action to reset all policies to their default values."""

    master_only: ClassVar[bool] = True

    def _service(self) -> PolicyManager:
        return PolicyManager()

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        self._service().reset_to_defaults()
        return "", 204
