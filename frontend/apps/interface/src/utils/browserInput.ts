export interface PageSize {
  width: number;
  height: number;
}

export type StreamMeta = {
  type: 'meta';
  url: string;
  title: string;
  can_go_back: boolean;
  can_go_forward: boolean;
} & PageSize;

export interface TextFieldState {
  id: number;
  password: boolean;
  multiline: boolean;
  inputmode: string;
  autocapitalize: string;
  autocorrect: string;
  value: string | null;
  start: number | null;
  end: number | null;
  shown: boolean;
  x: number;
  y: number;
  width: number;
  height: number;
  seq: number;
}

export interface RawTypingField {
  id?: undefined;
  seq?: number;
}

export type StreamServerMessage =
  | StreamMeta
  | { type: 'closed' }
  | { type: 'ping' }
  | { type: 'keyboard'; open: boolean; field: TextFieldState | RawTypingField | null };

export type MouseButtonName = 'left' | 'middle' | 'right' | 'none';

export type StreamInput =
  | {
      type: 'mouse';
      event: 'mousePressed' | 'mouseReleased' | 'mouseMoved';
      x: number;
      y: number;
      button: MouseButtonName;
      clickCount: number;
      modifiers: number;
      touch?: boolean;
    }
  | { type: 'wheel'; x: number; y: number; deltaX: number; deltaY: number; modifiers: number }
  | {
      type: 'key';
      event: 'keyDown' | 'keyUp';
      key: string;
      code: string;
      text: string | null;
      keyCode: number;
      modifiers: number;
    }
  | { type: 'text'; text: string }
  | { type: 'edit'; id: number; seq: number; start: number; end: number | null; text: string }
  | ({ type: 'size'; scale: number } & PageSize);

export interface Letterbox {
  x: number;
  y: number;
  width: number;
  height: number;
  scale: number;
}

export function letterbox(viewWidth: number, viewHeight: number, page: PageSize): Letterbox {
  const scale = Math.min(viewWidth / page.width, viewHeight / page.height);
  const width = page.width * scale;
  const height = page.height * scale;
  return { x: (viewWidth - width) / 2, y: (viewHeight - height) / 2, width, height, scale };
}

export interface PagePoint {
  x: number;
  y: number;
  inside: boolean;
}

export function toPagePoint(
  x: number,
  y: number,
  viewWidth: number,
  viewHeight: number,
  page: PageSize,
): PagePoint {
  const box = letterbox(viewWidth, viewHeight, page);
  const px = (x - box.x) / box.scale;
  const py = (y - box.y) / box.scale;
  return {
    x: Math.min(Math.max(px, 0), page.width),
    y: Math.min(Math.max(py, 0), page.height),
    inside: px >= 0 && py >= 0 && px <= page.width && py <= page.height,
  };
}

export interface ModifierKeys {
  altKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
}

export function modifiersOf(e: ModifierKeys): number {
  return (e.altKey ? 1 : 0) | (e.ctrlKey ? 2 : 0) | (e.metaKey ? 4 : 0) | (e.shiftKey ? 8 : 0);
}

export function buttonName(button: number): MouseButtonName {
  return (['left', 'middle', 'right'] as const)[button] ?? 'none';
}

export function heldButton(buttons: number): MouseButtonName {
  if (buttons & 1) return 'left';
  if (buttons & 4) return 'middle';
  if (buttons & 2) return 'right';
  return 'none';
}

export interface Press {
  time: number;
  x: number;
  y: number;
  button: number;
  count: number;
}

const MULTI_CLICK_MS = 500;
const MULTI_CLICK_SLOP_PX = 4;

export function nextPress(
  last: Press | null,
  time: number,
  x: number,
  y: number,
  button: number,
): Press {
  if (
    last &&
    last.button === button &&
    time - last.time <= MULTI_CLICK_MS &&
    Math.hypot(x - last.x, y - last.y) <= MULTI_CLICK_SLOP_PX
  ) {
    return { time, x, y, button, count: last.count + 1 };
  }
  return { time, x, y, button, count: 1 };
}

export function wheelPixels(delta: number, deltaMode: number, pageHeight: number): number {
  if (deltaMode === 1) return delta * 40;
  if (deltaMode === 2) return delta * pageHeight;
  return delta;
}

export interface KeyLike extends ModifierKeys {
  key: string;
  code: string;
  keyCode: number;
}

function typedText(e: KeyLike): string | null {
  if (e.metaKey || (e.ctrlKey && !e.altKey)) return null;
  if (e.key === 'Enter') return '\r';
  return [...e.key].length === 1 ? e.key : null;
}

export type KeyInput = Extract<StreamInput, { type: 'key' }>;

export function keyMessage(event: KeyInput['event'], e: KeyLike): KeyInput {
  return {
    type: 'key',
    event,
    key: e.key,
    code: e.code,
    text: event === 'keyDown' ? typedText(e) : null,
    keyCode: e.keyCode,
    modifiers: modifiersOf(e),
  };
}

export function isPasteShortcut(e: KeyLike): boolean {
  return (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'v';
}

export function keylessText(e: KeyLike): string | null {
  if (e.ctrlKey || e.metaKey) return null;
  if (e.key === 'Enter' && e.keyCode === 10) return ' ';
  return [...e.key].length === 1 && (!e.code || e.code === 'Unidentified') ? e.key : null;
}

export function withScheme(typed: string): string {
  return /^([a-z][a-z\d+.-]*:\/\/|(about|data|file):)/i.test(typed) ? typed : `https://${typed}`;
}

export interface TextChange {
  start: number;
  end: number;
  text: string;
}

export function textChange(before: string, after: string): TextChange | null {
  if (before === after) return null;
  const max = Math.min(before.length, after.length);
  let start = 0;
  while (start < max && before.charCodeAt(start) === after.charCodeAt(start)) start += 1;
  if (
    start > 0 &&
    before.charCodeAt(start - 1) >= 0xd800 &&
    before.charCodeAt(start - 1) <= 0xdbff
  ) {
    start -= 1;
  }
  let end = 0;
  while (
    end < before.length - start &&
    end < after.length - start &&
    before.charCodeAt(before.length - 1 - end) === after.charCodeAt(after.length - 1 - end)
  ) {
    end += 1;
  }
  if (
    end > 0 &&
    before.charCodeAt(before.length - end) >= 0xdc00 &&
    before.charCodeAt(before.length - end) <= 0xdfff
  ) {
    end -= 1;
  }
  return { start, end: before.length - end, text: after.slice(start, after.length - end) };
}
