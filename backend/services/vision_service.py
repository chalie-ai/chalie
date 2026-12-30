import logging
from typing import List, Optional, Dict

from configs.enums.provider_type import ProviderType
from configs.enums.thinking_level import ThinkingLevel

logger = logging.getLogger(__name__)

_VISION_SYSTEM = (
    "You are a precise vision assistant. Follow the user's instructions exactly."
)

_PROBE_MAX_TOKENS = 2048


def build_vision_config(provider: Dict[str, object]) -> Dict[str, object]:
    config: Dict[str, object] = {
        'platform': provider.get('platform', ''),
        'model': provider.get('model', ''),
    }
    if provider.get('api_key'):
        config['api_key'] = provider['api_key']
    if provider.get('host'):
        config['host'] = provider['host']
    return config


def send_images_with_config(config: Dict[str, object], images: List[Dict[str, object]],
                            prompt: str) -> Optional[str]:
    from services.provider_api import ProviderApiRequest  # noqa: PLC0415
    from services.provider_service import ProviderService  # noqa: PLC0415

    message: Dict[str, object] = {
        'role': 'user',
        'content': prompt,
        'images': images,
    }
    dto = ProviderApiRequest(
        system=_VISION_SYSTEM,
        messages=[message],
        type=ProviderType.VISION,
        thinking_mode=ThinkingLevel.NONE,
        cache_prefix=False,
        max_tokens=_PROBE_MAX_TOKENS,
    )
    try:
        response = ProviderService.call(config, dto, user_id=None)
    except Exception as exc:
        logger.warning("[Vision] send_images_with_config failed: %s", exc)
        raise
    text = (response.text or '').strip()
    return text or None
