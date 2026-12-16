from api.action import Action
from api.endpoints.policies import resolve_account_id
from api.request import Request
from flask.typing import ResponseReturnValue

from services.policy_manager import PolicyManager


class ResetAction(Action):
    """Action to reset all policies to their default values."""

    def _service(self) -> PolicyManager:
        return PolicyManager()

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        self._service().reset_to_defaults(resolve_account_id())
        return "", 204
