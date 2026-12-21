import logging
from typing import cast

logger = logging.getLogger(__name__)


class ProviderCacheService:
    """In-memory lazy cache for provider configurations, invalidated across
    processes via MemoryStore versioning; decryption happens only on cache miss."""

    _providers: dict[str, dict[str, object]] = {}
    _version: int | None = None


    @staticmethod
    def get_providers() -> dict[str, dict[str, object]]:

        current_version: int
        try:
            from services.memory_client import MemoryClientService
            store = MemoryClientService.create_connection()
            current_version = cast(int, store.get("providers:cache_version"))
            current_version = int(current_version) if current_version else 0
        except Exception as e:
            logger.warning(f"[ProviderCache] MemoryStore version check failed: {e}, using local cache")
            current_version = ProviderCacheService._version or 0

        if current_version != ProviderCacheService._version:
            logger.debug(f"[ProviderCache] Cache invalidated (version {ProviderCacheService._version} → {current_version})")
            ProviderCacheService._providers = {}
            ProviderCacheService._version = current_version

        if ProviderCacheService._providers:
            logger.debug(f"[ProviderCache] Cache hit: {len(ProviderCacheService._providers)} providers")
            return ProviderCacheService._providers

        logger.debug("[ProviderCache] Cache miss, fetching from DB")
        try:
            from services.provider_db_service import ProviderDbService

            service = ProviderDbService()

            db_providers = service.get_all_providers()

            providers_dict: dict[str, dict[str, object]] = {}
            for p in db_providers:
                entry: dict[str, object] = {
                    'id': p['id'],
                    'name': p['name'],
                    'platform': p['platform'],
                    'model': p['model'],
                }
                if p.get('host'):
                    entry['host'] = p['host']
                if p.get('api_key'):
                    entry['api_key'] = p['api_key']
                if p.get('dimensions'):
                    entry['dimensions'] = p['dimensions']
                if p.get('timeout'):
                    entry['timeout'] = p['timeout']
                if p.get('context_window'):
                    entry['context_window'] = p['context_window']
                providers_dict[cast(str, p['name'])] = entry

            vault_locked = False
            try:
                from services.vault_service import get_vault_service
                vault_locked = not get_vault_service().is_unlocked()
            except Exception:
                pass

            if providers_dict and not vault_locked:
                ProviderCacheService._providers = providers_dict
                ProviderCacheService._version = current_version
                logger.debug(f"[ProviderCache] Loaded {len(providers_dict)} providers from DB")
            elif vault_locked:
                ProviderCacheService._version = None
                logger.debug("[ProviderCache] Vault locked — not caching providers, will retry on next call")
            else:
                ProviderCacheService._version = None
                logger.debug("[ProviderCache] No providers found, will retry on next call")

            return providers_dict

        except Exception as e:
            ProviderCacheService._version = None
            logger.warning(f"[ProviderCache] DB fetch failed: {e}, returning empty dict")
            return {}


    @staticmethod
    def get_selected_provider() -> dict[str, object] | None:

        try:
            from services.provider_db_service import ProviderDbService

            service = ProviderDbService()
            selected = service.get_selected_provider()
            if selected:
                return {
                    'id': selected['id'],
                    'platform': selected['platform'],
                    'model': selected['model'],
                    'host': selected.get('host'),
                    'api_key': selected.get('api_key'),
                    'dimensions': selected.get('dimensions'),
                    'timeout': selected.get('timeout'),
                    'context_window': selected.get('context_window'),
                }
        except Exception as e:
            logger.debug(f"[ProviderCache] Failed to get selected provider: {e}")
        return None


    @staticmethod
    def chat_provider(user_id: int, provider_id: int | None) -> dict[str, object]:
        from services.account_provider_service import AccountProviderService

        allowed = AccountProviderService().allowed_provider_ids(user_id)
        providers = ProviderCacheService.get_providers()
        if provider_id is not None and provider_id in allowed:
            for entry in providers.values():
                if entry.get('id') == provider_id:
                    return entry
        selected = ProviderCacheService.get_selected_provider()
        if selected and selected.get('id') in allowed:
            return selected
        for candidate in allowed:
            for entry in providers.values():
                if entry.get('id') == candidate:
                    return entry
        return {}


    @staticmethod
    def invalidate() -> None:
        try:
            from services.memory_client import MemoryClientService
            store = MemoryClientService.create_connection()
            new_version = store.incr("providers:cache_version")
            logger.debug(f"[ProviderCache] Invalidated cache (new version: {new_version})")
        except Exception as e:
            logger.warning(f"[ProviderCache] MemoryStore version increment failed: {e}")

        ProviderCacheService._providers = {}
        ProviderCacheService._version = None
