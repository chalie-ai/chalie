import logging
import time
from typing import Dict, Optional, List, cast

from exceptions import EndpointError, ProviderError, VaultLockedError
from models.provider import Provider as ProviderModel
from models.setting import Setting
from services.database import Database
from services.log_utils import safe
from services.provider_api import DEFAULT_WINDOW_CAP, MAX_CONTEXT_WINDOW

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

        vision: int
        image_limit: Optional[int]
        video_limit: int
        if platform == 'codex_cli' or (self._requires_key(platform) and not api_key_val):
            logger.warning(
                "[Provider] Skipping vision probe on create for '%s' — "
                "%s",
                safe(data.get('name')),
                "codex_cli is chat-only" if platform == 'codex_cli' else "no api_key available",
            )
            vision, image_limit, video_limit = 0, 0, 0
        else:
            from services.vision_probe import probe_image_limit, probe_provider, probe_video_limit
            probe_config = {
                'platform': data.get('platform', ''),
                'model': default_model,
                'api_key': api_key_val,
                'host': data.get('host'),
                'name': data.get('name'),
            }
            quality = probe_provider(probe_config)
            vision = 1 if quality else 0
            image_limit = probe_image_limit(probe_config) if quality else 0
            video_limit = probe_video_limit(probe_config)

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
                supports_vision=vision,
                image_limit=image_limit,
                video_limit=video_limit,
                context_window=context_window,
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
                if eff_platform == 'codex_cli':
                    updates["supports_vision"] = 0
                    updates["image_limit"] = 0
                    updates["video_limit"] = 0
                elif self._requires_key(eff_platform) and not eff_api_key:
                    logger.warning(
                        "[Provider] Skipping vision re-probe for id=%s — no api_key available",
                        provider_id,
                    )
                    updates["supports_vision"] = 0
                    updates["image_limit"] = 0
                    updates["video_limit"] = 0
                else:
                    from services.vision_probe import probe_image_limit, probe_provider, probe_video_limit
                    probe_config = {
                        'platform': eff_platform, 'model': eff_model,
                        'api_key': eff_api_key, 'host': eff_host,
                        'name': current.get('name'),
                    }
                    quality = probe_provider(probe_config)
                    updates["supports_vision"] = 1 if quality else 0
                    updates["image_limit"] = probe_image_limit(probe_config) if quality else 0
                    updates["video_limit"] = probe_video_limit(probe_config)

                if "context_window" not in data:
                    probed = self._probe_context_window(
                        eff_platform, cast(str, eff_model),
                        cast(Optional[str], eff_host), cast(Optional[str], eff_api_key),
                    )
                    if probed is not None:
                        updates["context_window"] = probed
            elif eff_platform == 'codex_cli':
                updates["supports_vision"] = 0
                updates["image_limit"] = 0
                updates["video_limit"] = 0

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

    def _provider_roles(self, provider_id: int) -> List[str]:
        role_by_key = {
            'selected_provider_id': 'main',
            'vision_provider_id': 'vision',
            'video_provider_id': 'video',
            'delegate_provider_id': 'delegate',
        }
        rows = Setting.filter_in(
            "key",
            ['selected_provider_id', 'vision_provider_id', 'video_provider_id', 'delegate_provider_id'],
        ).select("key", "value")
        assigned = set()
        for row in rows:
            key = cast(str, row["key"])
            value = cast(str, row["value"])
            if not value:
                continue
            try:
                if int(value) == provider_id:
                    assigned.add(role_by_key[key])
            except (ValueError, TypeError):
                logger.warning(
                    "Ignoring non-numeric %s settings value %s while resolving "
                    "provider roles", key, safe(value)
                )
                continue
        return [role for role in ('main', 'vision', 'video', 'delegate') if role in assigned]

    def delete_provider(self, provider_id: int) -> bool:
        from models.account_provider import AccountProvider  # noqa: PLC0415

        if self._provider_roles(provider_id):
            raise ValueError(PROVIDER_IN_USE_MSG)
        with Database.transaction():
            AccountProvider.filter("provider_id", provider_id).delete()
            ProviderModel.filter("id", provider_id).delete()
        return True

    def get_selected_provider(self) -> Optional[Dict[str, object]]:
        value = Setting.get_value('selected_provider_id')
        if not value:
            return None
        try:
            provider_id = int(value)
            return self.get_provider_by_id(provider_id)
        except (ValueError, TypeError):
            return None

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

    def _resolve_vision_provider(self) -> tuple[Optional[Dict[str, object]], str]:
        value = Setting.get_value('vision_provider_id')
        if value:
            try:
                pid = int(value)
                provider = self.get_provider_by_id(pid)
                if provider and provider.get('supports_vision'):
                    return provider, 'explicit'
            except (ValueError, TypeError):
                pass
        selected = self.get_selected_provider()
        if selected and selected.get('supports_vision'):
            return selected, 'auto'
        return None, 'none'

    def get_vision_provider(self) -> Optional[Dict[str, object]]:
        provider, _ = self._resolve_vision_provider()
        return provider

    def get_vision_provider_status(self) -> Dict[str, object]:
        provider, source = self._resolve_vision_provider()
        return {'provider': provider, 'source': source}

    def seeing_vision_provider(self) -> Optional[Dict[str, object]]:
        provider = self.get_vision_provider()
        if provider is None or effective_image_limit(provider) <= 0:
            return None
        return provider

    def attach_limit(self, row: Dict[str, object]) -> int:
        limit = effective_image_limit(row)
        if limit > 0:
            return limit
        vision = self.seeing_vision_provider()
        return effective_image_limit(vision) if vision is not None else 0

    def set_vision_provider(self, provider_id: Optional[int]) -> None:
        with Database.transaction():
            if provider_id is None:
                Setting.delete_key('vision_provider_id')
            else:
                Setting.set(
                    'vision_provider_id', str(provider_id), 'int',
                    'ID of the provider used for image understanding',
                )

    def _resolve_video_provider(self) -> tuple[Optional[Dict[str, object]], str]:
        value = Setting.get_value('video_provider_id')
        if value:
            try:
                pid = int(value)
                provider = self.get_provider_by_id(pid)
                if provider and effective_video_limit(provider) > 0:
                    return provider, 'explicit'
            except (ValueError, TypeError):
                pass
        selected = self.get_selected_provider()
        if selected and effective_video_limit(selected) > 0:
            return selected, 'auto'
        return None, 'none'

    def get_video_provider(self) -> Optional[Dict[str, object]]:
        provider, _ = self._resolve_video_provider()
        return provider

    def get_video_provider_status(self) -> Dict[str, object]:
        provider, source = self._resolve_video_provider()
        return {'provider': provider, 'source': source}

    def set_video_provider(self, provider_id: Optional[int]) -> None:
        with Database.transaction():
            if provider_id is None:
                Setting.delete_key('video_provider_id')
            else:
                Setting.set(
                    'video_provider_id', str(provider_id), 'int',
                    'ID of the provider used for video understanding',
                )

    def _resolve_delegate_provider(self) -> tuple[Optional[Dict[str, object]], str]:
        value = Setting.get_value('delegate_provider_id')
        if value:
            try:
                pid = int(value)
                provider = self.get_provider_by_id(pid)
                if provider:
                    return provider, 'explicit'
            except (ValueError, TypeError):
                pass
        selected = self.get_selected_provider()
        if selected:
            return selected, 'auto'
        return None, 'none'

    def get_delegate_provider(self) -> Optional[Dict[str, object]]:
        provider, _ = self._resolve_delegate_provider()
        return provider

    def get_delegate_provider_status(self) -> Dict[str, object]:
        provider, source = self._resolve_delegate_provider()
        return {'provider': provider, 'source': source}

    def set_delegate_provider(self, provider_id: Optional[int]) -> None:
        with Database.transaction():
            if provider_id is None:
                Setting.delete_key('delegate_provider_id')
            else:
                Setting.set(
                    'delegate_provider_id', str(provider_id), 'int',
                    'ID of the provider used for subagent (delegate) turns',
                )
