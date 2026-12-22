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

from tools.browser.cdp import BrowserError, get, get_dict

if TYPE_CHECKING:
    from tools.browser.tabs import Tab

logger = logging.getLogger(__name__)

_OBJECT_GROUP = "chalie-text-focus"
_FRAMES = frozenset({"iframe", "frame"})

_INNERMOST = """
(() => {
  let e = document.activeElement;
  while (e) {
    const inner = e.shadowRoot?.activeElement || e.contentDocument?.activeElement;
    if (!inner) break;
    e = inner;
  }
  return e;
})();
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


def text_field_focused(tab: Tab, timeout: float) -> bool:
    try:
        return _focused(tab, timeout)
    except BrowserError as e:
        logger.debug("[BROWSER] no focused element for tab %s: %s", tab.id, e)
        return False
    finally:
        tab.browser.post("Runtime.releaseObjectGroup", {"objectGroup": _OBJECT_GROUP},
                         session_id=tab.session_id)


def _focused(tab: Tab, timeout: float) -> bool:
    frame_id = tab.id
    while (object_id := _innermost(tab, timeout, frame_id)) is not None:
        called = tab.browser.send("Runtime.callFunctionOn", {
            "objectId": object_id,
            "functionDeclaration": _TYPED,
            "returnByValue": True,
        }, session_id=tab.session_id, timeout=timeout)
        result = get_dict(called, "result")
        if result.get("value") is True:
            return True
        node = get_dict(tab.browser.send("DOM.describeNode", {"objectId": object_id},
                                         session_id=tab.session_id, timeout=timeout), "node")
        if get(node, "localName", str) not in _FRAMES:
            return False
        frame_id = get(node, "frameId", str)
    return False


def _innermost(tab: Tab, timeout: float, frame_id: str) -> str | None:
    world = tab.browser.send("Page.createIsolatedWorld", {"frameId": frame_id},
                             session_id=tab.session_id, timeout=timeout)
    evaluated = tab.browser.send("Runtime.evaluate", {
        "expression": _INNERMOST,
        "objectGroup": _OBJECT_GROUP,
        "contextId": get(world, "executionContextId", int),
    }, session_id=tab.session_id, timeout=timeout)
    object_id = get_dict(evaluated, "result").get("objectId")
    return object_id if isinstance(object_id, str) else None
