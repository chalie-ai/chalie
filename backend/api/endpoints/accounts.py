from __future__ import annotations

from typing import ClassVar, cast

from flask import g
from flask.typing import ResponseReturnValue

from api.endpoint import DocumentedResponse, Endpoint
from api.request import Request
from api.request.accounts import AccountRequest
from api.response.accounts import AccountCreated, AccountResponse
from exceptions import ConflictError, EndpointError, NotFoundError
from models.user import User
from services.account_provider_service import AccountProviderService
from services.account_service import AccountService, UsernameTaken
from services.time_utils import parse_utc


class Accounts(Endpoint):
    """CRUD endpoint for user accounts; master-only."""

    id_type: ClassVar[type[int] | type[str]] = int
    master_only: ClassVar[bool] = True
    request_dto = AccountRequest
    response_dto = {
        "get_all": DocumentedResponse(AccountResponse, listing=True),
        "get": DocumentedResponse(AccountResponse),
        "post": DocumentedResponse(
            AccountCreated,
            extras=(
                (400, "Invalid account data"),
                (409, "Username is already taken"),
            ),
        ),
        "delete": DocumentedResponse(
            extras=(
                (400, "The master account cannot be deleted"),
                (409, "Account has a thread that is still working"),
            ),
        ),
    }

    def get_all(self, page: int = 1, limit: int = 20) -> ResponseReturnValue:
        users = [self._to_response(user) for user in User.ordered()]
        total = len(users)
        start = (page - 1) * limit
        return AccountResponse.listing(users[start : start + limit], page, limit, total)

    def get(self, id: int | str) -> ResponseReturnValue:
        user = User.get(id)
        if user is None:
            raise NotFoundError("Account not found")
        return self._to_response(user).single()

    def post(self, id: int | str, data: Request | None) -> ResponseReturnValue:
        dto = cast(AccountRequest, data)
        if self.is_create(id):
            return self._create(dto)
        return self._edit(cast(int, id), dto)

    def delete(self, id: int | str) -> ResponseReturnValue:
        user_id = cast(int, id)
        if User.get(user_id) is None:
            raise NotFoundError("Account not found")
        try:
            AccountService.delete(user_id)
        except ValueError as exc:
            raise EndpointError(str(exc)) from exc
        return "", 204

    def _create(self, dto: AccountRequest) -> ResponseReturnValue:
        try:
            user, password = AccountService.create(
                cast(int, g.user_id),
                dto.username,
                name=(dto.name.strip() or None) if dto.name is not None else None,
                gender=(dto.gender.strip() or None) if dto.gender is not None else None,
                dob=(dto.dob.strip() or None) if dto.dob is not None else None,
                avatar=dto.avatar,
            )
        except UsernameTaken as exc:
            raise ConflictError(str(exc)) from exc
        except ValueError as exc:
            raise EndpointError(str(exc)) from exc
        created = self._to_response(user)
        return AccountCreated(**created.model_dump(), password=password).single(), 201

    def _edit(self, user_id: int, dto: AccountRequest) -> ResponseReturnValue:
        user = User.get(user_id)
        if user is None:
            raise NotFoundError("Account not found")
        try:
            AccountService.edit(
                user_id,
                username=dto.username,
                name=(dto.name.strip() or None) if dto.name is not None else None,
                gender=(dto.gender.strip() or None) if dto.gender is not None else None,
                dob=(dto.dob.strip() or None) if dto.dob is not None else None,
                avatar=dto.avatar if dto.avatar is not None else user.avatar,
            )
        except UsernameTaken as exc:
            raise ConflictError(str(exc)) from exc
        except ValueError as exc:
            raise EndpointError(str(exc)) from exc
        updated = User.get(user_id)
        if updated is None:
            raise NotFoundError("Account not found")
        return self._to_response(updated).single()

    @staticmethod
    def _to_response(user: User) -> AccountResponse:
        return AccountResponse(
            id=cast(int, user.id),
            username=user.username,
            name=user.name,
            gender=user.gender,
            dob=user.dob,
            avatar=user.avatar,
            uploaded_avatars=AccountService.uploaded_avatars(cast(int, user.id)),
            active=bool(user.active),
            is_master=user.is_master,
            provider_ids=AccountProviderService().allowed_provider_ids(cast(int, user.id)),
            created_at=parse_utc(user.created_at) if user.created_at is not None else None,
        )