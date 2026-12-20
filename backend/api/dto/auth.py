from __future__ import annotations

from pydantic import Field

from .base import DTO


class AuthAccount(DTO):
    id: int
    username: str
    name: str | None
    avatar: str
    theme: str
    is_master: bool


class AuthStatus(DTO):
    has_master_account: bool
    has_providers: bool
    has_session: bool
    vault_state: str
    has_vision_provider: bool
    account: AuthAccount | None = None


class RegisterRequest(DTO):
    username: str = Field(min_length=1)
    password: str = Field(min_length=8)


class LoginRequest(DTO):
    username: str = Field(min_length=1)
    password: str = Field(min_length=1)


class TokenResponse(DTO):
    access_token: str
    token_type: str
    expires_in: int
    refresh_token: str
    vault_state: str


class AuthorizeRequest(DTO):
    redirect_uri: str = Field(min_length=1)
    state: str = ""
    code_challenge: str = Field(min_length=1)
    code_challenge_method: str = Field(min_length=1)


class AuthorizeResponse(DTO):
    redirect: str


class LogoutRequest(DTO):
    refresh_token: str = Field(min_length=1)


class LogoutResponse(DTO):
    ok: bool
