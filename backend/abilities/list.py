from __future__ import annotations

import json
import logging
from typing import TYPE_CHECKING, ClassVar, Optional, cast

from abilities._ability import Ability
from abilities._result import ToolResult
from configs.enums.param_key import Keys
from contracts.params.list_params_bag import (
    ListAddParams,
    ListAllParams,
    ListCheckParams,
    ListClearParams,
    ListCreateParams,
    ListDeleteParams,
    ListParamsBag,
    ListRemoveParams,
    ListRenameParams,
    ListViewParams,
)
from contracts.params.param_bag import ParamBag
from configs.enums.ability_category import AbilityCategory

if TYPE_CHECKING:
    from services.list_service import ListService as _ListService

logger = logging.getLogger(__name__)

_VALID_ACTIONS = (
    "list_all", "create", "view",
    "add", "check", "remove",
    "clear", "rename", "delete",
)


class ListAbility(Ability[ListParamsBag]):
    ACTION_REQUIRED: ClassVar[dict[str, tuple[str, ...]]] = {
        "list_all": (),
        "create": (Keys.name_,),
        "view": (),
        "add": (Keys.items,),
        "check": (Keys.items,),
        "remove": (Keys.items,),
        "clear": (),
        "rename": (Keys.name_,),
        "delete": (),
    }

    PARAMS: ClassVar[type[ParamBag] | None] = ListParamsBag

    SEARCHABLE_AS: ClassVar[tuple[str, ...]] = ("checklist", "todo list", "shopping list", "lists")
    NAME: ClassVar[str] = "list"
    CATEGORY: ClassVar[AbilityCategory] = AbilityCategory.PRODUCTIVITY
    CARD_OBJECT: ClassVar[tuple[str, ...]] = ("id",)

    def get_summary(self) -> str:
        return "Create and manage named lists — shopping, to-do, chores — addressed by name or id."

    def get_examples(self) -> list[str]:
        return [
            "create a grocery list and add milk, eggs, and bread",
            "show me all my lists",
            "add bananas to the shopping list",
            "check off milk on the groceries list",
            "remove eggs from the shopping list",
            "rename my chores list to weekend chores",
            "delete list abc12345",
        ]

    def get_search_tooltip(self) -> str:
        return "list and checklist manager"

    _PARAMETERS: ClassVar[dict[str, object]] = {
        "type": "object",
        "properties": {
            Keys.action: {
                "type": "string",
                "enum": list(_VALID_ACTIONS),
                "description": (
                    "list_all: return all lists. "
                    "create: make a new list. "
                    "view: read a list. "
                    "add: append items. "
                    "check: toggle checked state per item. "
                    "remove: remove specific items. "
                    "clear: empty a list but keep it. "
                    "rename: change a list's name. "
                    "delete: delete a list entirely."
                ),
            },
            Keys.list: {
                "type": "string",
                "description": (
                    "List name or id; addresses an existing list for "
                    "view/add/check/remove/clear/rename/delete. A partial name that "
                    "matches more than one list returns the candidates to pick from by id."
                ),
            },
            Keys.name_: {
                "type": "string",
                "description": "New list name; used for create and rename only.",
            },
            Keys.items: {
                "type": "array",
                "items": {},
                "description": (
                    "create/add/remove: string array, e.g. [\"milk\",\"eggs\"]. "
                    "check: object array, e.g. [{\"content\":\"milk\",\"checked\":true}]. "
                    "Item text may be a partial name; an ambiguous term returns the "
                    "matching items to pick from. Always a real JSON array, never a "
                    "serialised string. Optional for create."
                ),
            },
        },
        "required": [Keys.action],
    }

    def get_parameters(self) -> dict[str, object]:
        return self._PARAMETERS

    def run(self, params: ListParamsBag) -> ToolResult:
        mp = self.mp
        if mp is None:
            raise RuntimeError("list.run() dispatched without a bound MessageProcessor")
        user_id = mp.config.user_id

        if not isinstance(
            params,
            (
                ListAllParams,
                ListCreateParams,
                ListViewParams,
                ListAddParams,
                ListCheckParams,
                ListRemoveParams,
                ListClearParams,
                ListRenameParams,
                ListDeleteParams,
            ),
        ):
            return ToolResult.err(
                f"Unknown {self.NAME} params bag: {type(params).__name__}.",
                code="unknown-action",
                valid=_VALID_ACTIONS,
            )

        from services.list_service import ListService

        service = ListService()

        if isinstance(params, ListAllParams):
            return self._handle_list_all(service, user_id)
        if isinstance(params, ListCreateParams):
            return self._handle_create(service, user_id, params)
        if isinstance(params, ListViewParams):
            return self._handle_view(service, user_id, params)
        if isinstance(params, ListAddParams):
            return self._handle_add(service, user_id, params)
        if isinstance(params, ListCheckParams):
            return self._handle_check(service, user_id, params)
        if isinstance(params, ListRemoveParams):
            return self._handle_remove(service, user_id, params)
        if isinstance(params, ListClearParams):
            return self._handle_clear(service, user_id, params)
        if isinstance(params, ListRenameParams):
            return self._handle_rename(service, user_id, params)
        return self._handle_delete(service, user_id, params)

    @classmethod
    def enrich_rich_payload(cls, payload: dict[str, object], user_id: int) -> dict[str, object]:
        list_id = payload.get("id") if isinstance(payload, dict) else None
        if not list_id:
            return payload
        from services.list_service import ListService

        service = ListService()
        fresh = _fe_payload(service, cast(str, list_id), user_id)
        return fresh if fresh else payload

    def _handle_list_all(self, service: "_ListService", user_id: int) -> ToolResult:
        rows: list[dict[str, object]] = [
            {
                "id": lst["id"],
                "name": lst["name"],
                "item_count": lst["item_count"],
                "checked_count": lst["checked_count"],
            }
            for lst in service.get_all_lists(user_id)
        ]
        if not rows:
            return ToolResult.no_results()
        return ToolResult.ok(rows, count=len(rows))

    def _handle_create(self, service: "_ListService", user_id: int, params: ListCreateParams) -> ToolResult:
        name = params.name_
        items = _normalize_string_items(params.items)
        try:
            list_id = service.create_list(user_id, name)
        except ValueError as e:
            return ToolResult.err(str(e), code="duplicate-name", hint="choose a different name.")

        if items:
            added = service.add_items(user_id, list_id, items)
            if added < len(items):
                logger.info(
                    "[LIST SKILL] create: added %d/%d items to list '%s' (id=%s) — some skipped (dedupe or empty)",
                    added, len(items), name, list_id,
                )
        return _ok_list(service, user_id, list_id)

    def _handle_view(self, service: "_ListService", user_id: int, params: ListViewParams) -> ToolResult:
        lst = _resolve_list(service, user_id, params)
        if isinstance(lst, ToolResult):
            return lst
        return _ok_list(service, user_id, cast(str, lst["id"]))

    def _handle_add(self, service: "_ListService", user_id: int, params: ListAddParams) -> ToolResult:
        lst = _resolve_list(service, user_id, params)
        if isinstance(lst, ToolResult):
            return lst

        cleaned = _normalize_string_items(params.items)
        if not cleaned:
            return ToolResult.err(
                "'items' must contain at least one non-empty string.",
                code="invalid-items",
                hint="pass a JSON array of item strings, e.g. [\"milk\",\"eggs\"].",
            )

        added = service.add_items(user_id, cast(str, lst["id"]), cleaned)
        if added == 0:
            return ToolResult.err(
                "No items added (all duplicates or empty).",
                code="no-items-added",
                hint="the items are already on the list.",
            )
        return _ok_list(service, user_id, cast(str, lst["id"]))

    def _handle_check(self, service: "_ListService", user_id: int, params: ListCheckParams) -> ToolResult:
        lst = _resolve_list(service, user_id, params)
        if isinstance(lst, ToolResult):
            return lst

        to_check, to_uncheck = _split_check_items(params.items)
        if not to_check and not to_uncheck:
            return ToolResult.err(
                "Each item must have 'content' (string) and 'checked' (bool).",
                code="invalid-items",
                hint="e.g. [{\"content\":\"milk\",\"checked\":true}].",
            )

        resolved_check = _resolve_items(lst, to_check)
        if isinstance(resolved_check, ToolResult):
            return resolved_check
        resolved_uncheck = _resolve_items(lst, to_uncheck)
        if isinstance(resolved_uncheck, ToolResult):
            return resolved_uncheck

        if resolved_check:
            service.check_items(user_id, cast(str, lst["id"]), resolved_check)
        if resolved_uncheck:
            service.uncheck_items(user_id, cast(str, lst["id"]), resolved_uncheck)
        return _ok_list(service, user_id, cast(str, lst["id"]))

    def _handle_remove(self, service: "_ListService", user_id: int, params: ListRemoveParams) -> ToolResult:
        lst = _resolve_list(service, user_id, params)
        if isinstance(lst, ToolResult):
            return lst

        cleaned = _normalize_string_items(params.items)
        if not cleaned:
            return ToolResult.err(
                "'items' must contain at least one non-empty string.",
                code="invalid-items",
                hint="pass a JSON array of item strings to remove.",
            )

        resolved = _resolve_items(lst, cleaned)
        if isinstance(resolved, ToolResult):
            return resolved

        service.remove_items(user_id, cast(str, lst["id"]), resolved)
        return _ok_list(service, user_id, cast(str, lst["id"]))

    def _handle_clear(self, service: "_ListService", user_id: int, params: ListClearParams) -> ToolResult:
        lst = _resolve_list(service, user_id, params)
        if isinstance(lst, ToolResult):
            return lst
        service.clear_list(user_id, cast(str, lst["id"]))
        return _ok_list(service, user_id, cast(str, lst["id"]))

    def _handle_rename(self, service: "_ListService", user_id: int, params: ListRenameParams) -> ToolResult:
        lst = _resolve_list(service, user_id, params)
        if isinstance(lst, ToolResult):
            return lst

        new_name = params.name_
        if not service.rename_list(user_id, cast(str, lst["id"]), new_name):
            return ToolResult.err(
                f"Rename failed — name {new_name!r} is already in use.",
                code="duplicate-name",
                hint="choose a different name.",
            )
        return _ok_list(service, user_id, cast(str, lst["id"]))

    def _handle_delete(self, service: "_ListService", user_id: int, params: ListDeleteParams) -> ToolResult:
        lst = _resolve_list(service, user_id, params)
        if isinstance(lst, ToolResult):
            return lst

        if not service.delete_list(user_id, cast(str, lst["id"])):
            return ToolResult.err(
                f"Failed to delete {lst['name']!r}.",
                code="delete-failed",
            )
        return ToolResult.ok({"id": lst["id"], "name": lst["name"], "deleted": True})


def _resolve_list(service: "_ListService", user_id: int, params: "ListViewParams | ListAddParams | ListCheckParams | ListRemoveParams | ListClearParams | ListRenameParams | ListDeleteParams") -> "dict[str, object] | ToolResult":
    target = params.list_
    if not target:
        return ToolResult.err(
            "No list specified.",
            code="missing-target",
            hint="pass the list name or id as 'list'.",
        )

    by_id = service.get_list(user_id, target)
    if by_id is not None:
        return by_id

    lists = service.get_all_lists(user_id)
    lowered = target.lower()
    exact = [lst for lst in lists if cast(str, lst["name"]).lower() == lowered]
    if len(exact) == 1:
        return cast("dict[str, object]", service.get_list(user_id, cast(str, exact[0]["id"])))

    substring = [lst for lst in lists if lowered in cast(str, lst["name"]).lower()]
    if len(substring) == 1:
        return cast("dict[str, object]", service.get_list(user_id, cast(str, substring[0]["id"])))
    if len(substring) > 1:
        return ToolResult.err(
            f"{target!r} matches {len(substring)} list(s); re-call with the exact id. "
            f"Candidates: {_candidate_json(substring)}",
            code="ambiguous-match",
            hint="re-issue the action with 'list' set to the chosen candidate id.",
            count=len(substring),
        )
    return ToolResult.err(
        f"No list matching {target!r} was found.",
        code="list-not-found",
        hint="use action=list_all to see available lists.",
    )


def _candidate_json(lists: list[dict[str, object]]) -> str:
    rows = [{"id": lst["id"], "name": lst["name"]} for lst in lists]
    return json.dumps(rows, ensure_ascii=False, separators=(",", ":"))


def _resolve_items(lst: dict[str, object], terms: list[str]) -> "list[str] | ToolResult":
    contents = [cast(str, item["content"]) for item in cast(list[dict[str, object]], lst.get("items", []))]
    resolved: list[str] = []
    for term in terms:
        lowered = term.strip().lower()
        exact = [c for c in contents if c.lower() == lowered]
        if exact:
            resolved.append(exact[0])
            continue
        substring = [c for c in contents if lowered in c.lower()]
        if len(substring) == 1:
            resolved.append(substring[0])
            continue
        if len(substring) > 1:
            rows = json.dumps(substring, ensure_ascii=False, separators=(",", ":"))
            return ToolResult.err(
                f"{term!r} matches {len(substring)} item(s) in {lst['name']!r}; "
                f"re-call with the exact text. Candidates: {rows}",
                code="ambiguous-match",
                hint="re-issue the action with the exact item text.",
                count=len(substring),
            )
        return ToolResult.err(
            f"No item matching {term!r} in {lst['name']!r}.",
            code="item-not-found",
            hint="use action=view to see the list's items.",
        )
    return resolved


def _rows(items: list[dict[str, object]]) -> list[dict[str, object]]:
    return [
        {
            "id": item["id"],
            "text": item["content"],
            "done": bool(item["checked"]),
            "position": item["position"],
        }
        for item in items
    ]


def _body(lst: dict[str, object]) -> dict[str, object]:
    return {"id": lst["id"], "name": lst["name"], "items": _rows(cast("list[dict[str, object]]", lst.get("items", [])))}


def _fe_card(lst: dict[str, object]) -> dict[str, object]:
    return {
        "id": lst["id"],
        "name": lst["name"],
        "items": [
            {"content": item["content"], "checked": bool(item["checked"]), "id": item["id"]}
            for item in cast(list[dict[str, object]], lst.get("items", []))
        ],
    }


def _fe_payload(service: "_ListService", list_id: str, user_id: int) -> Optional[dict[str, object]]:
    lst = service.get_list(user_id, list_id)
    return _fe_card(lst) if lst else None


def _ok_list(service: "_ListService", user_id: int, list_id: str) -> ToolResult:
    lst = service.get_list(user_id, list_id)
    if lst is None:
        return ToolResult.err(
            f"No list with id {list_id!r}.",
            code="list-not-found",
            hint="use action=list_all to see available lists.",
        )
    return ToolResult.ok(_body(lst), rich=_fe_card(lst), count=len(cast(list[object], lst.get("items", []))))


def _normalize_string_items(items: list[object]) -> list[str]:
    texts = (i.get("content") if isinstance(i, dict) else i for i in items)
    return [t.strip() for t in texts if isinstance(t, str) and t.strip()]


def _split_check_items(raw_items: list[object]) -> tuple[list[str], list[str]]:
    to_check: list[str]
    to_uncheck: list[str]
    to_check, to_uncheck = [], []
    for item in raw_items:
        if not isinstance(item, dict):
            continue
        content = (item.get("content") or "").strip()
        if not content:
            continue
        if "checked" not in item:
            continue
        (to_check if item["checked"] else to_uncheck).append(content)
    return to_check, to_uncheck
