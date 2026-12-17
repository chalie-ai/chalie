from __future__ import annotations

import logging
from typing import cast

from models.list import List
from models.list_item import ListItem
from services.database import Database
from services.log_utils import safe
from services.write_queue_service import get_write_queue

logger = logging.getLogger(__name__)


class ListService:
    """Deterministic, user-scoped, id-addressed list management."""

    def __init__(self) -> None:
        self._write_queue = get_write_queue()

    def create_list(
        self,
        user_id: int,
        name: str,
        list_type: str = 'checklist',
    ) -> str:
        existing = self._find_by_name(user_id, name)
        if existing:
            raise ValueError(f"A list named '{name}' already exists.")

        try:
            def _insert_list(_name: str = name, _type: str = list_type) -> str:
                with Database.transaction():
                    lst = List(name=_name, list_type=_type, user_id=user_id)
                    lst.save()
                    return cast(str, lst.id)

            list_id = cast(str, self._write_queue.submit_sync(_insert_list))
            logger.info("[LISTS] Created list '%s' (id=%s)", safe(name), list_id)
            return list_id

        except Exception as e:
            if 'unique' in str(e).lower() or 'duplicate' in str(e).lower():
                raise ValueError(f"A list named '{name}' already exists.") from e
            logger.exception(f"[LISTS] Failed to create list: {e}")
            raise

    def delete_list(self, user_id: int, list_id: str) -> bool:
        list_row = self._get_list_row(user_id, list_id)
        if not list_row:
            return False

        try:
            def _soft_delete(_id: str = list_id) -> int:
                with Database.transaction():
                    return List.soft_delete(user_id, _id)

            updated = cast(int, self._write_queue.submit_sync(_soft_delete)) > 0
            if updated:
                logger.info("[LISTS] Deleted list '%s' (id=%s)", safe(list_row.name), list_id)
            return True

        except Exception as e:
            logger.exception(f"[LISTS] delete_list failed: {e}")
            return False

    def clear_list(self, user_id: int, list_id: str) -> int:
        list_row = self._get_list_row(user_id, list_id)
        if not list_row:
            return -1

        try:
            def _clear_items(_id: str = list_id) -> int:
                with Database.transaction():
                    return ListItem.clear_active(_id, user_id)

            count = cast(int, self._write_queue.submit_sync(_clear_items))
            if count > 0:
                self._touch_list(user_id, list_id)
                logger.info(f"[LISTS] Cleared {count} items from list '{list_row.name}'")
            return count

        except Exception as e:
            logger.exception(f"[LISTS] clear_list failed: {e}")
            return -1

    def rename_list(self, user_id: int, list_id: str, new_name: str) -> bool:
        list_row = self._get_list_row(user_id, list_id)
        if not list_row:
            return False

        existing = self._find_by_name(user_id, new_name)
        if existing and existing.id != list_id:
            logger.warning(f"[LISTS] Cannot rename to '{new_name}' — name already in use")
            return False

        old_name = list_row.name
        try:
            def _rename(_id: str = list_id, _new_name: str = new_name) -> int:
                with Database.transaction():
                    return List.update_fields(user_id, _id, {"name": _new_name})

            updated = cast(int, self._write_queue.submit_sync(_rename)) > 0
            if updated:
                logger.info(f"[LISTS] Renamed list '{old_name}' -> '{new_name}'")
            return updated

        except Exception as e:
            logger.exception(f"[LISTS] rename_list failed: {e}")
            return False

    def update_list(
        self,
        user_id: int,
        list_id: str,
        *,
        name: str | None = None,
        list_type: str | None = None,
    ) -> dict[str, object] | None:
        list_row = self._get_list_row(user_id, list_id)
        if not list_row:
            return None

        if name is not None and name != list_row.name:
            existing = self._find_by_name(user_id, name)
            if existing and existing.id != list_id:
                raise ValueError(f"A list named '{name}' already exists.")

        fields: dict[str, object] = {}
        if name is not None:
            fields["name"] = name
        if list_type is not None:
            fields["list_type"] = list_type
        if not fields:
            return self.get_list(user_id, list_id)

        try:
            def _update(_id: str = list_id, _fields: dict[str, object] = fields) -> None:
                with Database.transaction():
                    List.update_fields(user_id, _id, _fields)

            self._write_queue.submit_sync(_update)
            logger.info("[LISTS] Updated list '%s' (id=%s)", safe(name or list_row.name), list_id)
            return self.get_list(user_id, list_id)
        except Exception:
            logger.exception("[LISTS] update_list failed")
            return None

    def get_list(self, user_id: int, list_id: str) -> dict[str, object] | None:
        lst = self._get_list_row(user_id, list_id)
        if lst is None:
            return None

        try:
            items = self._active_items(user_id, cast(str, lst.id))
            return {
                'id': lst.id,
                'name': lst.name,
                'list_type': lst.list_type,
                'created_at': lst.created_at,
                'updated_at': lst.updated_at,
                'items': items,
                'item_count': len(items),
                'checked_count': sum(1 for it in items if it['checked']),
            }
        except Exception as e:
            logger.exception(f"[LISTS] get_list failed: {e}")
            return None

    def get_all_lists(self, user_id: int) -> list[dict[str, object]]:
        try:
            rows = List.with_counts(user_id)
            return [
                {
                    'id': row[0],
                    'name': row[1],
                    'list_type': row[2],
                    'created_at': row[3],
                    'updated_at': row[4],
                    'item_count': row[5] or 0,
                    'checked_count': row[6] or 0,
                }
                for row in rows
            ]

        except Exception as e:
            logger.exception(f"[LISTS] get_all_lists failed: {e}")
            return []

    def add_items(
        self,
        user_id: int,
        list_id: str,
        items: list[str],
        dedupe: bool = True,
    ) -> int:
        list_row = self._get_list_row(user_id, list_id)
        if not list_row:
            logger.warning("[LISTS] List '%s' not found", safe(list_id))
            return 0

        if not items:
            return 0

        try:
            def _add_items_block(_id: str = list_id, _items: list[str] = items, _dedupe: bool = dedupe) -> int:
                with Database.transaction():
                    max_pos = ListItem.max_position(_id, user_id)
                    existing_normalized: set[str] = (
                        ListItem.active_normalized_contents(_id, user_id) if _dedupe else set()
                    )

                    added = 0
                    for item_content in _items:
                        if not item_content or not item_content.strip():
                            continue

                        normalized = item_content.strip().lower()

                        if _dedupe and normalized in existing_normalized:
                            continue

                        removed_id = ListItem.find_removed_by_content(_id, normalized, user_id)
                        if removed_id is not None:
                            max_pos += 1
                            ListItem.revive(removed_id, max_pos, user_id)
                        else:
                            max_pos += 1
                            ListItem(list_id=_id, content=item_content.strip(), position=max_pos).save()

                        existing_normalized.add(normalized)
                        added += 1

                    return added

            added = cast(int, self._write_queue.submit_sync(_add_items_block))

            if added > 0:
                self._touch_list(user_id, list_id)
                logger.info("[LISTS] Added %d items to list '%s'", added, safe(list_row.name))

            return added

        except Exception as e:
            logger.exception(f"[LISTS] add_items failed: {e}")
            return 0

    def remove_items(self, user_id: int, list_id: str, items: list[str]) -> int:
        list_row = self._get_list_row(user_id, list_id)
        if not list_row or not items:
            return 0

        try:
            def _remove_items_block(_id: str = list_id, _items: list[str] = items) -> int:
                with Database.transaction():
                    removed = 0
                    for item_content in _items:
                        normalized = item_content.strip().lower()
                        removed += ListItem.remove_by_content(_id, normalized, user_id)
                    return removed

            removed = cast(int, self._write_queue.submit_sync(_remove_items_block))
            if removed > 0:
                self._touch_list(user_id, list_id)
                logger.info(f"[LISTS] Removed {removed} items from list '{list_row.name}'")
            return removed

        except Exception as e:
            logger.exception(f"[LISTS] remove_items failed: {e}")
            return 0

    def check_items(self, user_id: int, list_id: str, items: list[str]) -> int:
        return self._set_checked(user_id, list_id, items, checked=True)

    def uncheck_items(self, user_id: int, list_id: str, items: list[str]) -> int:
        return self._set_checked(user_id, list_id, items, checked=False)

    def _set_checked(self, user_id: int, list_id: str, items: list[str], checked: bool) -> int:
        list_row = self._get_list_row(user_id, list_id)
        if not list_row or not items:
            return 0

        try:
            def _set_checked_block(_id: str = list_id, _items: list[str] = items, _checked: bool = checked) -> int:
                with Database.transaction():
                    count = 0
                    for item_content in _items:
                        normalized = item_content.strip().lower()
                        count += ListItem.set_checked_by_content(_id, normalized, _checked, user_id)
                    return count

            count = cast(int, self._write_queue.submit_sync(_set_checked_block))
            if count > 0:
                self._touch_list(user_id, list_id)
            return count

        except Exception as e:
            logger.exception(f"[LISTS] _set_checked failed: {e}")
            return 0

    def get_items(self, user_id: int, list_id: str) -> list[dict[str, object]] | None:
        if self._get_list_row(user_id, list_id) is None:
            return None
        try:
            return [{**it, 'checked': bool(it['checked'])} for it in self._active_items(user_id, list_id)]
        except Exception:
            logger.exception("[LISTS] get_items failed")
            return None

    def add_item(self, user_id: int, list_id: str, content: str) -> dict[str, object] | None:
        list_row = self._get_list_row(user_id, list_id)
        if not list_row:
            return None
        try:
            def _insert(_id: str = list_id, _content: str = content) -> str:
                with Database.transaction():
                    position = ListItem.max_position(_id, user_id) + 1
                    item = ListItem(list_id=_id, content=_content, position=position)
                    item.save()
                    return cast(str, item.id)

            item_id = cast(str, self._write_queue.submit_sync(_insert))
            self._touch_list(user_id, list_id)
            logger.info("[LISTS] Added item to list '%s' (id=%s)", safe(list_row.name), item_id)
            return self._get_item_row(user_id, list_id, item_id)
        except Exception:
            logger.exception("[LISTS] add_item failed")
            return None

    def update_item(
        self,
        user_id: int,
        list_id: str,
        item_id: str,
        *,
        content: str | None = None,
        checked: bool | None = None,
        position: int | None = None,
    ) -> dict[str, object] | None:
        if self._get_item_row(user_id, list_id, item_id) is None:
            return None

        fields: dict[str, object] = {}
        if content is not None:
            fields["content"] = content
        if checked is not None:
            fields["checked"] = 1 if checked else 0
        if position is not None:
            fields["position"] = position
        if not fields:
            return self._get_item_row(user_id, list_id, item_id)

        try:
            def _update(
                _item_id: str = item_id,
                _list_id: str = list_id,
                _fields: dict[str, object] = fields,
            ) -> None:
                with Database.transaction():
                    ListItem.update_fields(_item_id, _list_id, _fields, user_id)

            self._write_queue.submit_sync(_update)
            self._touch_list(user_id, list_id)
            return self._get_item_row(user_id, list_id, item_id)
        except Exception:
            logger.exception("[LISTS] update_item failed")
            return None

    def delete_item(self, user_id: int, list_id: str, item_id: str) -> bool:
        if self._get_item_row(user_id, list_id, item_id) is None:
            return False
        try:
            def _soft_remove(_item_id: str = item_id, _list_id: str = list_id) -> None:
                with Database.transaction():
                    ListItem.soft_remove(_item_id, _list_id, user_id)

            self._write_queue.submit_sync(_soft_remove)
            self._touch_list(user_id, list_id)
            logger.info("[LISTS] Removed item %s from list %s", item_id, list_id)
            return True
        except Exception:
            logger.exception("[LISTS] delete_item failed")
            return False

    def _active_items(self, user_id: int, list_id: str) -> list[dict[str, object]]:
        items = ListItem.active(list_id, user_id)
        return [
            {
                'id': item.id, 'content': item.content, 'checked': item.checked,
                'position': item.position, 'added_at': item.added_at, 'updated_at': item.updated_at,
            }
            for item in items
        ]

    def _get_item_row(self, user_id: int, list_id: str, item_id: str) -> dict[str, object] | None:
        item = ListItem.by_id_in_list(item_id, list_id, user_id)
        if item is None:
            return None
        return {
            'id': item.id, 'content': item.content, 'checked': bool(item.checked),
            'position': item.position, 'added_at': item.added_at, 'updated_at': item.updated_at,
        }

    def _get_list_row(self, user_id: int, list_id: str) -> List | None:
        if not list_id:
            return None
        try:
            return List.by_id(user_id, list_id)
        except Exception as e:
            logger.exception(f"[LISTS] _get_list_row failed: {e}")
            return None

    def _find_by_name(self, user_id: int, name: str) -> List | None:
        if not name:
            return None
        try:
            return List.find_by_name(user_id, name)
        except Exception as e:
            logger.exception(f"[LISTS] _find_by_name failed: {e}")
            return None

    def _touch_list(self, user_id: int, list_id: str) -> None:
        def _touch(_id: str = list_id) -> None:
            with Database.transaction():
                List.touch(user_id, _id)

        try:
            self._write_queue.submit(_touch)
        except Exception as e:
            logger.warning(f"[LISTS] _touch_list failed (non-fatal): {e}")