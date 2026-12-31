import logging
import time
from typing import Callable, Dict, NamedTuple, Optional, List, cast

from configs.enums.provider_type import ProviderType
from exceptions import EndpointError, ProviderError, VaultLockedError
from models.provider import Provider as ProviderModel
from models.setting import Setting
from services.database import Database
from services.log_utils import safe
from services.provider_api import DEFAULT_WINDOW_CAP, MAX_CONTEXT_WINDOW
from services.vision_probe import probe_image_limit, probe_provider, probe_video_limit

logger = logging.getLogger(__name__)

PROVIDER_IN_USE_MSG = (
    "This provider is in use as the main, vision, video, or delegate provider and "
    "cannot be deleted. Clear or reassign that role first."
)


def missing_host_msg(platform: str) -> str:
    return (
        f"{platform} provider requires 'host' field "
        "(base URL, e.g. 'https://api.minimax.io/anthropic')"
    )


def missing_key_msg(platform: str) -> str:
    return f"{platform} provider requires 'api_key' field"


def effective_image_limit(row: Dict[str, object]) -> int:
    limit = row.get("image_limit")
    if limit is not None:
        return cast(int, limit)
    return 1 if row.get("supports_vision") else 0


def effective_video_limit(row: Dict[str, object]) -> int:
    return cast(int, row.get("video_limit") or 0)


FILE_LIMITS: Dict[str, Callable[[Dict[str, object]], int]] = {
    "image": effective_image_limit,
    "video": effective_video_limit,
}


class ProviderRole(NamedTuple):
    """A job a provider can be pinned to; the main provider does it when none is."""

    setting: str
    purpose: str
    can_serve: Callable[[Dict[str, object]], bool]


PROVIDER_ROLES = {
    ProviderType.VISION: ProviderRole(
        'vision_provider_id', 'image understanding', lambda row: effective_image_limit(row) > 0,
    ),
    ProviderType.VIDEO: ProviderRole(
        'video_provider_id', 'video understanding', lambda row: effective_video_limit(row) > 0,
    ),
    ProviderType.DELEGATE: ProviderRole(
        'delegate_provider_id', 'subagent (delegate) turns', lambda row: True,
    ),
}


_ROLE_SEEING = {"image": ProviderType.VISION, "video": ProviderType.VIDEO}

_NO_SIGHT: Dict[str, object] = {'supports_vision': 0, 'image_limit': 0, 'video_limit': 0}


class ProviderDbService:

    @staticmethod
    def _seal_api_key(value: str) -> str:
        import base64
        from services.vault_service import get_vault_service
        return base64.b64encode(get_vault_service().encrypt_str(value)).decode()

    @staticmethod
    def _unseal_api_key(encrypted_val: Optional[str]) -> Optional[str]:
        if not encrypted_val:
            return None
        import base64
        from services.vault_service import get_vault_service
        try:
            return get_vault_service().decrypt_str(base64.b64decode(encrypted_val))
        except VaultLockedError:
            return None

    def _provider_to_dict(self, provider: ProviderModel) -> Dict[str, object]:
        result: Dict[str, object] = {
            "id": provider.id,
            "name": provider.name,
            "platform": provider.platform,
            "model": provider.model,
            "host": provider.host,
            "api_key": None,
            "dimensions": provider.dimensions,
            "timeout": provider.timeout,
            "supports_vision": bool(provider.supports_vision),
            "image_limit": provider.image_limit,
            "video_limit": provider.video_limit,
            "context_window": provider.context_window,
        }
        if provider.api_key:
            try:
                result["api_key"] = self._unseal_api_key(provider.api_key)
            except Exception:
                logger.warning(
                    "[Provider] Decrypt failed for provider id=%s", provider.id,
                )
                result["decrypt_failed"] = True
        return result

    def get_all_providers(self) -> List[Dict[str, object]]:
        return [self._provider_to_dict(p) for p in ProviderModel.order_by("name").get()]

    def list_providers_summary(self) -> List[Dict[str, object]]:
        return [
            {
                "id": row["id"],
                "name": row["name"],
                "platform": row["platform"],
                "model": row["model"],
                "host": row["host"],
                "api_key": "***" if row["has_api_key"] else None,
                "dimensions": row["dimensions"],
                "timeout": row["timeout"],
                "supports_vision": bool(cast(int, row["supports_vision"])),
                "image_limit": row["image_limit"],
                "video_limit": row["video_limit"],
                "context_window": row.get("context_window"),
            }
            for row in ProviderModel.list_summaries()
        ]

    def get_provider_by_id(self, provider_id: int) -> Optional[Dict[str, object]]:
        provider = ProviderModel.get(provider_id)
        if provider is None:
            return None
        return self._provider_to_dict(provider)

    @staticmethod
    def _reject_unconfigurable(platform: str, data: Dict[str, object]) -> None:
        from services.llm_clients.registry import PROVIDERS_BY_PLATFORM  # noqa: PLC0415

        client = PROVIDERS_BY_PLATFORM.get(platform)
        if client is None or not client.REQUIRES_HOST or client.DEFAULT_BASE_URL:
            return

        if not data.get("host"):
            raise ValueError(missing_host_msg(platform))
        if client.REQUIRES_KEY and not data.get("api_key"):
            raise ValueError(missing_key_msg(platform))

    @staticmethod
    def _check_connection(
        platform: str, model: str, host: Optional[str], api_key: Optional[str],
    ) -> None:
        from services.provider_probe import (  # noqa: PLC0415
            check_api_provider,
            check_codex_provider,
            check_ollama_provider,
        )

        start = time.time()
        if platform == 'ollama':
            outcome = check_ollama_provider(host or '', model, start)
        elif platform == 'codex_cli':
            outcome = check_codex_provider(model, start)
        else:
            outcome = check_api_provider(api_key, host, platform, model, start)
        if not outcome.success:
            raise EndpointError(outcome.error or "Provider connection check failed")

    def _probe_sight(
        self, platform: str, model: object, host: object, api_key: object, name: object,
    ) -> Dict[str, object]:
        if platform == 'codex_cli' or (self._requires_key(platform) and not api_key):
            logger.warning(
                "[Provider] Skipping vision probe for '%s' — %s",
                safe(name),
                "codex_cli is chat-only" if platform == 'codex_cli' else "no api_key available",
            )
            return _NO_SIGHT
        config: Dict[str, object] = {
            'platform': platform, 'model': model, 'api_key': api_key, 'host': host, 'name': name,
        }
        sees = probe_provider(config)
        return {
            'supports_vision': int(sees),
            'image_limit': probe_image_limit(config) if sees else 0,
            'video_limit': probe_video_limit(config),
        }

    def create_provider(self, data: Dict[str, object]) -> Optional[Dict[str, object]]:
        default_model = data.get("model")
        if not isinstance(default_model, str) or not default_model:
            raise ValueError("'model' is required")

        platform = str(data.get("platform") or "")
        self._reject_unconfigurable(platform, data)

        api_key_val = cast(Optional[str], data.get("api_key"))
        self._check_connection(
            platform, default_model,
            cast(Optional[str], data.get("host")), api_key_val,
        )
        encrypted_key = self._seal_api_key(api_key_val) if api_key_val else None

        sight = self._probe_sight(
            platform, default_model, data.get("host"), api_key_val, data.get("name"),
        )

        context_window = data.get("context_window")
        if context_window is not None:
            context_window = self._validate_context_window(context_window)
        else:
            context_window = self._probe_context_window(
                str(platform), default_model,
                cast(Optional[str], data.get("host")), api_key_val,
            )

        with Database.transaction():
            provider = ProviderModel(
                name=data["name"],
                platform=data["platform"],
                model=default_model,
                host=data.get("host"),
                api_key=encrypted_key,
                dimensions=data.get("dimensions"),
                timeout=data.get("timeout", 120),
                context_window=context_window,
                **sight,
            ).save()
        new_id = provider.id
        if self.get_selected_provider() is None:
            self.set_selected_provider(cast(int, new_id))

        return self.get_provider_by_id(cast(int, new_id))

    def update_provider(self, provider_id: int, data: Dict[str, object]) -> Optional[Dict[str, object]]:
        updates: Dict[str, object] = {}

        for key in ["name", "platform", "model", "host", "dimensions", "timeout"]:
            if key in data:
                updates[key] = data[key]

        if "context_window" in data:
            cw = data["context_window"]
            if cw is None:
                updates["context_window"] = None
            else:
                updates["context_window"] = self._validate_context_window(cw)

        _probe_fields = {'platform', 'model', 'host', 'api_key'}
        if _probe_fields & set(data.keys()):
            current = self.get_provider_by_id(provider_id) or {}
            eff_platform = str(data.get('platform', current.get('platform', '')) or '')
            eff_model = data.get('model', current.get('model', ''))
            eff_host = data.get('host', current.get('host'))
            eff_api_key = data['api_key'] if 'api_key' in data else current.get('api_key')
            payload_key = data.get('api_key')
            connection_changed = (
                eff_platform != str(current.get('platform', '') or '')
                or eff_model != current.get('model', '')
                or (str(eff_host or '').strip().rstrip('/') != str(current.get('host') or '').strip().rstrip('/'))
                or (isinstance(payload_key, str) and payload_key and payload_key != current.get('api_key'))
            )
            if connection_changed:
                self._check_connection(
                    eff_platform, cast(str, eff_model),
                    cast(Optional[str], eff_host), cast(Optional[str], eff_api_key),
                )
                updates.update(self._probe_sight(
                    eff_platform, eff_model, eff_host, eff_api_key, current.get('name'),
                ))

                if "context_window" not in data:
                    probed = self._probe_context_window(
                        eff_platform, cast(str, eff_model),
                        cast(Optional[str], eff_host), cast(Optional[str], eff_api_key),
                    )
                    if probed is not None:
                        updates["context_window"] = probed
            elif eff_platform == 'codex_cli':
                updates.update(_NO_SIGHT)
            elif current.get('video_limit') is None:
                updates['video_limit'] = probe_video_limit({**current, **data})

        if "api_key" in data:
            if data["api_key"] is None:
                updates["api_key"] = None
            else:
                updates["api_key"] = self._seal_api_key(cast(str, data["api_key"]))

        if not updates:
            return self.get_provider_by_id(provider_id)

        with Database.transaction():
            ProviderModel.filter("id", provider_id).update(**updates)
            ProviderModel.touch(provider_id)

        return self.get_provider_by_id(provider_id)

    def pin_context_window(self, config: Dict[str, object]) -> int:
        platform = cast(str, config.get("platform") or "")
        model = cast(str, config.get("model") or "")

        stored = config.get("context_window")
        if isinstance(stored, int) and not isinstance(stored, bool) and stored > 0:
            return min(stored, MAX_CONTEXT_WINDOW)

        window = self._probe_context_window(
            platform, model,
            cast(Optional[str], config.get("host")),
            cast(Optional[str], config.get("api_key")),
        )
        if window is None:
            raise ProviderError(
                f"Cannot determine the context window for platform={platform} "
                f"model={model} — the provider could not be probed. Fix the host "
                f"or credential, or set the window on the provider explicitly."
            )

        provider_id = config.get("id")
        if isinstance(provider_id, int):
            try:
                from services.provider_probe import invalidate_provider_cache  # noqa: PLC0415
                self.update_provider(provider_id, {"context_window": window})
                invalidate_provider_cache()
                logger.info(
                    "[Provider] Pinned context window %d for id=%s (platform=%s model=%s)",
                    window, provider_id, platform, model,
                )
            except Exception:
                logger.exception(
                    "[Provider] Could not persist context window %d for id=%s",
                    window, provider_id,
                )
        else:
            logger.warning(
                "[Provider] Probed context window %d for platform=%s model=%s but the "
                "config carries no row id — cannot persist, so this will re-probe",
                window, platform, model,
            )
        config["context_window"] = window
        return window

    @staticmethod
    def _probe_context_window(
        platform: str, model: str, host: Optional[str], api_key: Optional[str],
    ) -> Optional[int]:
        try:
            from services.provider_service import ProviderService  # noqa: PLC0415
            window = ProviderService.run(
                {'platform': platform, 'model': model, 'host': host, 'api_key': api_key},
                lambda client: client.get_context_limit(),
            )
        except Exception as exc:
            logger.warning(
                "[Provider] Context-window probe failed for platform=%s model=%s: %s",
                platform, model, exc,
            )
            return None
        if not isinstance(window, int) or window < 1:
            logger.warning(
                "[Provider] No context window reported for platform=%s model=%s — "
                "leaving it unset; the next send re-probes it",
                platform, model,
            )
            return None
        return min(window, DEFAULT_WINDOW_CAP)

    @staticmethod
    def _validate_context_window(value: object) -> int:
        if not isinstance(value, int) or isinstance(value, bool):
            raise ValueError("context_window must be an integer")
        if value < 1:
            raise ValueError("context_window must be >= 1")
        if value > MAX_CONTEXT_WINDOW:
            logger.info(
                "[Provider] context_window %s clamped to %s (MAX_CONTEXT_WINDOW)",
                value, MAX_CONTEXT_WINDOW,
            )
            return MAX_CONTEXT_WINDOW
        return value

    def _is_in_use(self, provider_id: int) -> bool:
        keys = ['selected_provider_id', *(role.setting for role in PROVIDER_ROLES.values())]
        return any(Setting.get_value(key) == str(provider_id) for key in keys)

    def delete_provider(self, provider_id: int) -> bool:
        from models.account_provider import AccountProvider  # noqa: PLC0415

        if self._is_in_use(provider_id):
            raise ValueError(PROVIDER_IN_USE_MSG)
        with Database.transaction():
            AccountProvider.filter("provider_id", provider_id).delete()
            ProviderModel.filter("id", provider_id).delete()
        return True

    def _pinned_provider(self, setting: str) -> Optional[Dict[str, object]]:
        value = Setting.get_value(setting)
        try:
            return self.get_provider_by_id(int(value)) if value else None
        except ValueError:
            return None

    def get_selected_provider(self) -> Optional[Dict[str, object]]:
        return self._pinned_provider('selected_provider_id')

    def set_selected_provider(self, provider_id: int) -> None:
        with Database.transaction():
            Setting.set(
                'selected_provider_id', str(provider_id), 'int',
                'ID of the active LLM provider',
            )

    @staticmethod
    def _requires_key(platform: str) -> bool:
        from services.llm_clients.registry import platform_requires_key  # noqa: PLC0415

        return platform_requires_key(platform)

    def role_provider_status(self, role: ProviderType) -> tuple[Optional[Dict[str, object]], str]:
        setting, _, can_serve = PROVIDER_ROLES[role]
        pinned = self._pinned_provider(setting)
        if pinned and can_serve(pinned):
            return pinned, 'explicit'
        selected = self.get_selected_provider()
        if selected and can_serve(selected):
            return selected, 'auto'
        return None, 'none'

    def role_provider(self, role: ProviderType) -> Optional[Dict[str, object]]:
        return self.role_provider_status(role)[0]

    def set_role_provider(self, role: ProviderType, provider_id: Optional[int]) -> None:
        setting, purpose, _ = PROVIDER_ROLES[role]
        with Database.transaction():
            if provider_id is None:
                Setting.delete_key(setting)
            else:
                Setting.set(
                    setting, str(provider_id), 'int', f'ID of the provider used for {purpose}',
                )

    def provider_seeing(self, kind: str) -> Optional[Dict[str, object]]:
        return self.role_provider(_ROLE_SEEING[kind])

    def attach_limit(self, row: Dict[str, object]) -> int:
        limit = effective_image_limit(row)
        if limit > 0:
            return limit
        vision = self.provider_seeing("image")
        return effective_image_limit(vision) if vision is not None else 0
