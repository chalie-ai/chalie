import logging

from models.scheduled_item import ScheduledItem
from services.database import Database
from services.embedding_utils import pack_embedding

logger = logging.getLogger(__name__)

LOG_PREFIX = "[SCHEDULER]"


def delete_scheduled_item(item_id: int, user_id: int) -> int:
    with Database.transaction():
        affected = ScheduledItem.filter("id", item_id).filter("user_id", user_id).delete()
        if affected:
            ScheduledItem.delete_embedding(item_id)
        return affected


def embed_scheduled_item(item_id: int, message: str) -> None:
    try:
        from services.embedding_service import get_embedding_service

        emb_service = get_embedding_service()
        embedding = emb_service.generate_embedding(message)
        if not embedding:
            return

        packed = pack_embedding(embedding)
        if packed is None:
            return
        ScheduledItem.write_embedding(item_id, packed)

        logger.debug(f"{LOG_PREFIX} Embedded scheduled item {item_id}")
    except Exception as e:
        logger.warning(f"{LOG_PREFIX} Failed to embed scheduled item {item_id}: {e}")
