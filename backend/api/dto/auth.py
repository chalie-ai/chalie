from __future__ import annotations

from pydantic import Field

from .base import DTO


class AuthStatus(DTO):
    has_master_account: bool
    has_providers: bool
    has_session: bool
    vault_state: str
    has_vision_provider: bool


class RegisterRequest(DTO):
    username: str = Field(min_length=1)
    password: str = Field(min_length=8)


class LoginRequest(DTO):
    username: str = Field(min_length=1)
    password: str = Field(min_length=1)


class DeviceTokenRequest(DTO):
    code: str = Field(min_length=1)
    code_verifier: str = Field(min_length=1)


class DeviceTokenResponse(DTO):
    token: str


class VaultResult(DTO):
    ok: bool
    vault_state: str
