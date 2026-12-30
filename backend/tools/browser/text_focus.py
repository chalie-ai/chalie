# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import logging
from typing import TYPE_CHECKING

from tools.browser.cdp import BrowserError, get, get_dict, get_objects

if TYPE_CHECKING:
    from tools.browser.tabs import Tab

logger = logging.getLogger(__name__)

FOCUS_SIGNAL = "chalieFocus"
_OBJECT_GROUP = "chalie-text-focus"
_WORLD = "chalie-text-focus"
_FRAMES = frozenset({"iframe", "frame"})

_ACTIVE = f"""
function (watch) {{
  if (watch) {{
    globalThis.chalieFocusReport ??= event => event.isTrusted && {FOCUS_SIGNAL}('');
    this.addEventListener('focusin', globalThis.chalieFocusReport, true);
    this.defaultView?.addEventListener('blur', globalThis.chalieFocusReport);
  }}
  return this.activeElement;
}}
"""

_TYPED = """
function () {
  const name = this.localName;
  const kind = String(this.type ?? '').toLowerCase();
  const textish = name === 'textarea'
    || (name === 'input'
        && ['text', 'search', 'url', 'tel', 'email', 'password', 'number'].includes(kind));
  return Boolean(
    (this.isContentEditable || (textish && !this.readOnly && !this.disabled))
    && this.inputMode !== 'none');
}
"""


def text_field_focused(tab: Tab, timeout: float, watch: bool) -> bool:
    with tab.focus_check:
        try:
            return _focused(tab, timeout, watch)
        except BrowserError as e:
            logger.debug("[BROWSER] no focused element for tab %s: %s", tab.id, e)
            return False
        finally:
            tab.browser.post("Runtime.releaseObjectGroup", {"objectGroup": _OBJECT_GROUP},
                             session_id=tab.session_id)


def _focused(tab: Tab, timeout: float, watch: bool) -> bool:
    frame_id = tab.id
    while (found := _innermost(tab, timeout, frame_id, watch)) is not None:
        element, node = found
        if get(node, "localName", str) not in _FRAMES:
            return _typed(tab, timeout, element)
        frame_id = get(node, "frameId", str)
    return False


def _innermost(tab: Tab, timeout: float, frame_id: str, watch: bool) -> tuple[str, dict[str, object]] | None:
    context = _world(tab, timeout, frame_id, watch)
    root = _root(tab, timeout, context)
    found = None
    while (element := _active(tab, timeout, root, watch)) is not None:
        node = _node(tab, timeout, element)
        found = (element, node)
        shadow = _shadow(node)
        if shadow is None:
            break
        root = _resolve(tab, timeout, context, shadow)
    return found


def _ask(tab: Tab, timeout: float, method: str, params: dict[str, object]) -> dict[str, object]:
    return tab.browser.send(method, params, session_id=tab.session_id, timeout=timeout)


def _world(tab: Tab, timeout: float, frame_id: str, watch: bool) -> int:
    created = _ask(tab, timeout, "Page.createIsolatedWorld", {"frameId": frame_id, "worldName": _WORLD})
    context = get(created, "executionContextId", int)
    if watch:
        _ask(tab, timeout, "Runtime.addBinding", {"name": FOCUS_SIGNAL, "executionContextId": context})
    return context


def _root(tab: Tab, timeout: float, context: int) -> str:
    evaluated = _ask(tab, timeout, "Runtime.evaluate", {
        "expression": "document",
        "objectGroup": _OBJECT_GROUP,
        "contextId": context,
    })
    return get(get_dict(evaluated, "result"), "objectId", str)


def _active(tab: Tab, timeout: float, object_id: str, watch: bool) -> str | None:
    called = _ask(tab, timeout, "Runtime.callFunctionOn", {
        "objectId": object_id,
        "functionDeclaration": _ACTIVE,
        "arguments": [{"value": watch}],
    })
    result = get_dict(called, "result").get("objectId")
    return result if isinstance(result, str) else None


def _node(tab: Tab, timeout: float, object_id: str) -> dict[str, object]:
    described = _ask(tab, timeout, "DOM.describeNode", {"objectId": object_id})
    return get_dict(described, "node")


def _shadow(node: dict[str, object]) -> dict[str, object] | None:
    roots = get_objects(node, "shadowRoots") if "shadowRoots" in node else []
    for root in roots:
        if get(root, "shadowRootType", str) != "user-agent":
            return root
    return None


def _resolve(tab: Tab, timeout: float, context: int, shadow: dict[str, object]) -> str:
    resolved = _ask(tab, timeout, "DOM.resolveNode", {
        "backendNodeId": get(shadow, "backendNodeId", int),
        "executionContextId": context,
        "objectGroup": _OBJECT_GROUP,
    })
    return get(get_dict(resolved, "object"), "objectId", str)


def _typed(tab: Tab, timeout: float, object_id: str) -> bool:
    called = _ask(tab, timeout, "Runtime.callFunctionOn", {
        "objectId": object_id,
        "functionDeclaration": _TYPED,
        "returnByValue": True,
    })
    return get_dict(called, "result").get("value") is True
