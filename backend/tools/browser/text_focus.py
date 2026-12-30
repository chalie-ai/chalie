# Copyright 2026 Chalie AI
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0

from __future__ import annotations

import logging
from collections.abc import Callable
from typing import TYPE_CHECKING, TypeVar

from tools.browser.cdp import BrowserError, get, get_dict, get_list, get_objects

if TYPE_CHECKING:
    from tools.browser.tabs import Tab

logger = logging.getLogger(__name__)

_T = TypeVar("_T")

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

_SPOTS = r"""
const spotsOf = root => {
  const spots = [];
  let text = '';
  let open = false;
  let pending = false;
  let gap = false;
  let gapAt = null;
  let here = [root, 0];
  const put = (node, k, ch) => {
    if (pending) {
      spots.push(here);
      text += '\n';
      pending = false;
    }
    spots.push([node, k]);
    text += ch;
    here = [node, k + 1];
    open = true;
    gap = false;
  };
  const block = el => el.localName === 'div' || el.localName === 'p';
  const walk = node => {
    for (const child of [...node.childNodes]) {
      if (child.nodeType === 3) {
        const style = getComputedStyle(child.parentElement ?? root).whiteSpaceCollapse;
        const keepAll = style === 'preserve' || style === 'break-spaces';
        for (let k = 0; k < child.data.length; k++) {
          const ch = child.data[k];
          if (ch === '\uFEFF' || ch === '\u200B') {
            continue;
          }
          if (!keepAll && ' \t\n'.includes(ch)) {
            if (!gap) {
              gapAt = [child, k];
            }
            while (k + 1 < child.data.length && ' \t\n'.includes(child.data[k + 1])) {
              k++;
            }
            gap = true;
          } else {
            if (gap && !(text === '' || text.endsWith('\n') || pending)) {
              spots.push(gapAt);
              text += ' ';
            }
            put(child, k, ch === '\u00A0' ? ' ' : ch);
          }
        }
      } else if (child.nodeType === 1) {
        if (child.localName === 'br') {
          if (pending) {
            spots.push(here);
            text += '\n';
            pending = false;
          }
          here = [child.parentNode, [...child.parentNode.childNodes].indexOf(child)];
          pending = true;
          open = false;
          gap = false;
        } else {
          if (block(child) && open) {
            pending = true;
            open = false;
          }
          walk(child);
          if (block(child) && open) {
            pending = true;
            open = false;
          }
        }
      }
    }
  };
  walk(root);
  return {text, spots: spots.concat([here])};
};
"""

_FIELD = "function () {\n" + _SPOTS + """
  const name = this.localName;
  const kind = String(this.type ?? '').toLowerCase();
  const textish = name === 'textarea'
    || (name === 'input'
        && ['text', 'search', 'url', 'tel', 'email', 'password', 'number'].includes(kind));
  if (!((this.isContentEditable || (textish && !this.readOnly && !this.disabled))
        && this.inputMode !== 'none')) {
    return null;
  }
  const shownOf = el => {
    let shown = false;
    if (el.checkVisibility({opacityProperty: true, visibilityProperty: true})) {
      const rect = el.getBoundingClientRect();
      const font = parseFloat(getComputedStyle(el).fontSize);
      const left = Math.max(rect.left, 0);
      const top = Math.max(rect.top, 0);
      const right = Math.min(rect.right, innerWidth);
      const bottom = Math.min(rect.bottom, innerHeight);
      if (rect.width >= font && rect.height >= font && right > left && bottom > top) {
        const hit = el.getRootNode().elementFromPoint((left + right) / 2, (top + bottom) / 2);
        shown = Boolean(hit) && (hit === el || el.contains(hit));
      }
    }
    return shown;
  };
  const editable = this.isContentEditable;
  const password = name === 'input' && kind === 'password';
  const multiline = editable || name === 'textarea';
  const own = String(this.inputMode ?? '');
  const fallback = name === 'input' && ['email', 'url', 'tel', 'search'].includes(kind) ? kind
    : name === 'input' && kind === 'number' ? 'decimal' : 'text';
  const masked = ['email', 'url', 'tel', 'number', 'password'].includes(kind);
  const bad = name === 'input' && kind === 'number' && this.validity?.badInput === true;
  const selectable = multiline || (name === 'input'
    && ['text', 'search', 'url', 'tel', 'password'].includes(kind));
  const shown = shownOf(this);
  let value;
  let start = null;
  let end = null;
  if (editable) {
    for (const el of this.querySelectorAll('*')) {
      if (!['br', 'div', 'p', 'span'].includes(el.localName) || el.isContentEditable === false) {
        return {};
      }
    }
    const {text, spots} = spotsOf(this);
    value = text;
    const selection = this.getRootNode().getSelection?.() ?? this.ownerDocument.getSelection();
    const range = selection && selection.rangeCount > 0 ? selection.getRangeAt(0) : null;
    if (!range || !this.contains(range.commonAncestorContainer)) {
      start = end = text.length;
    } else {
      const map = (node, offset) => {
        const probe = this.ownerDocument.createRange();
        probe.setStart(node, offset);
        probe.setEnd(node, offset);
        for (let i = 0; i < spots.length; i++) {
          if (probe.comparePoint(spots[i][0], spots[i][1]) >= 0) {
            return i;
          }
        }
        return text.length;
      };
      start = map(range.startContainer, range.startOffset);
      end = map(range.endContainer, range.endOffset);
    }
  } else {
    value = password || bad ? null : String(this.value ?? '');
    start = selectable && !password ? this.selectionStart : null;
    end = selectable && !password ? this.selectionEnd : null;
  }
  return {
    password,
    multiline,
    inputmode: own && own !== 'none' ? own : fallback,
    autocapitalize: masked ? 'none' : String(this.autocapitalize ?? ''),
    autocorrect: masked ? 'off' : String(this.getAttribute('autocorrect') ?? ''),
    value,
    start,
    end,
    shown,
  };
}
"""

_BOX = ("x", "y", "width", "height")

_SELECT = "function (start, end) {\n" + _SPOTS + """
  if (this.isContentEditable) {
    const {text, spots} = spotsOf(this);
    const from = Math.min(start, text.length);
    const to = Math.min(end === null ? text.length : end, text.length);
    const selection = this.getRootNode().getSelection?.() ?? this.ownerDocument.getSelection();
    selection.setBaseAndExtent(spots[from][0], spots[from][1], spots[to][0], spots[to][1]);
    return;
  }
  if (this.selectionStart !== null) {
    const last = end === null ? this.value.length : end;
    if (this.selectionStart !== start || this.selectionEnd !== last) {
      this.setSelectionRange(start, last);
    }
    return;
  }
  const selection = this.ownerDocument.getSelection();
  selection.modify('move', 'backward', 'documentboundary');
  for (let i = 0; i < start; i++) {
    selection.modify('move', 'forward', 'character');
  }
  if (end === null) {
    selection.modify('extend', 'forward', 'documentboundary');
  } else {
    for (let i = 0; i < end - start; i++) {
      selection.modify('extend', 'forward', 'character');
    }
  }
}
"""


def focused_field(tab: Tab, timeout: float, watch: bool) -> dict[str, object] | None:
    return _guarded(tab, lambda: _focused(tab, timeout, watch))


def edit_field(tab: Tab, timeout: float, field_id: int, start: int, end: int | None,
               text: str) -> None:
    _guarded(tab, lambda: _edit(tab, timeout, field_id, start, end, text))


def _guarded(tab: Tab, call: Callable[[], _T]) -> _T | None:
    with tab.focus_check:
        try:
            return call()
        except BrowserError as e:
            logger.debug("[BROWSER] no focused element for tab %s: %s", tab.id, e)
            return None
        finally:
            tab.browser.post("Runtime.releaseObjectGroup", {"objectGroup": _OBJECT_GROUP},
                             session_id=tab.session_id)


def _focused(tab: Tab, timeout: float, watch: bool) -> dict[str, object] | None:
    found = _element(tab, timeout, watch)
    if found is None:
        return None
    return _field(tab, timeout, *found)


def _element(tab: Tab, timeout: float, watch: bool) -> tuple[str, dict[str, object]] | None:
    frame_id = tab.id
    while (found := _innermost(tab, timeout, frame_id, watch)) is not None:
        if get(found[1], "localName", str) not in _FRAMES:
            return found
        frame_id = get(found[1], "frameId", str)
    return None


def _edit(tab: Tab, timeout: float, field_id: int, start: int, end: int | None,
          text: str) -> None:
    found = _element(tab, timeout, False)
    if found is None:
        return
    element, node = found
    if get(node, "backendNodeId", int) != field_id:
        return
    _ask(tab, timeout, "Runtime.callFunctionOn", {
        "objectId": element,
        "functionDeclaration": _SELECT,
        "arguments": [{"value": start}, {"value": end}],
    })
    if text == "\n":
        _ask(tab, timeout, "Input.dispatchKeyEvent", {
            "type": "keyDown",
            "key": "Enter",
            "code": "Enter",
            "windowsVirtualKeyCode": 13,
            "text": "\r",
        })
        _ask(tab, timeout, "Input.dispatchKeyEvent", {
            "type": "keyUp",
            "key": "Enter",
            "code": "Enter",
            "windowsVirtualKeyCode": 13,
        })
    elif text:
        _ask(tab, timeout, "Input.insertText", {"text": text})
    elif end is None or end > start:
        _ask(tab, timeout, "Input.dispatchKeyEvent", {
            "type": "rawKeyDown",
            "key": "Backspace",
            "code": "Backspace",
            "windowsVirtualKeyCode": 8,
        })
        _ask(tab, timeout, "Input.dispatchKeyEvent", {
            "type": "keyUp",
            "key": "Backspace",
            "code": "Backspace",
            "windowsVirtualKeyCode": 8,
        })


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


def _field(tab: Tab, timeout: float, object_id: str, node: dict[str, object]) -> dict[str, object] | None:
    called = _ask(tab, timeout, "Runtime.callFunctionOn", {
        "objectId": object_id,
        "functionDeclaration": _FIELD,
        "returnByValue": True,
    })
    fields = get_dict(called, "result").get("value")
    if not isinstance(fields, dict):
        return None
    if not fields:
        return {}
    quads = get_list(_ask(tab, timeout, "DOM.getContentQuads", {"objectId": object_id}), "quads")
    field: dict[str, object] = {"id": get(node, "backendNodeId", int), **fields}
    if quads:
        field.update(_box(quads[0]))
    else:
        field.update(dict.fromkeys(_BOX, 0.0), shown=False)
    return field


def _box(quad: object) -> dict[str, float]:
    if not isinstance(quad, list) or len(quad) != 8:
        raise BrowserError(f"Protocol error: malformed quad {str(quad)[:200]}")
    numbers: list[float] = []
    for value in quad:
        if isinstance(value, bool) or not isinstance(value, (int, float)):
            raise BrowserError(f"Protocol error: no number in {str(quad)[:200]}")
        numbers.append(float(value))
    xs = numbers[::2]
    ys = numbers[1::2]
    return {"x": min(xs), "y": min(ys), "width": max(xs) - min(xs), "height": max(ys) - min(ys)}
