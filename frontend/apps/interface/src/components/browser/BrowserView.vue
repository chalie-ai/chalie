<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef } from 'vue';
import { LoadingSkeleton } from '@chalie/shared';
import { browser as browserApi } from '../../api';
import { useBrowserStore } from '../../stores/browser';
import PageTextBox from './PageTextBox.vue';
import {
  buttonName,
  heldButton,
  isPasteShortcut,
  keyMessage,
  keylessText,
  letterbox,
  modifiersOf,
  nextPress,
  toPagePoint,
  wheelPixels,
  type ModifierKeys,
  type MouseButtonName,
  type PagePoint,
  type PageSize,
  type KeyInput,
  type Press,
  type StreamInput,
  type StreamMeta,
  type StreamServerMessage,
  type TextFieldState,
} from '../../utils/browserInput';

type MouseInput = Extract<StreamInput, { type: 'mouse' }>;
type WheelInput = Extract<StreamInput, { type: 'wheel' }>;

const props = defineProps<{ tabId: string }>();
const emit = defineEmits<{ meta: [meta: StreamMeta] }>();

const RETRY_FIRST_MS = 1000;
const RETRY_MAX_MS = 30_000;
const SIZE_SETTLE_MS = 150;
const TAP_SLOP_PX = 8;
const TEXT_MAX = 4096;
const PASTE_BOX_WIDTH = 120;
const PASTE_BOX_HEIGHT = 44;

const browser = useBrowserStore();
const rootRef = ref<HTMLDivElement | null>(null);
const canvasRef = ref<HTMLCanvasElement | null>(null);
const keysRef = ref<HTMLTextAreaElement | null>(null);
const boxRef = ref<InstanceType<typeof PageTextBox> | null>(null);
const textField = shallowRef<TextFieldState | null>(null);
const place = ref({ left: '0px', top: '0px', width: '0px', height: '0px' });
const live = ref(false);
const ended = ref(false);
const pasteBox = ref<{ left: number; top: number } | null>(null);

let editSeq = 0;

let socket: WebSocket | null = null;
let retryDelay = RETRY_FIRST_MS;
let retryTimer: ReturnType<typeof setTimeout> | null = null;
let disposed = false;
let observer: ResizeObserver | null = null;
let sizeTimer: ReturnType<typeof setTimeout> | null = null;

let meta: StreamMeta | null = null;
let frame: ImageBitmap | null = null;
let nextFrame: Blob | null = null;
let decoding = false;

let lastPress: Press | null = null;
let pressedPointer: number | null = null;
interface TouchTrack {
  pointerId: number;
  startX: number;
  startY: number;
  lastX: number;
  lastY: number;
  scrolling: boolean;
}
let touch: TouchTrack | null = null;
let displaced: TouchTrack | null = null;
let pasteSpot: { x: number; y: number } | null = null;
let composing = false;
const held = new Map<string, KeyInput>();

let pendingMove: MouseInput | null = null;
let pendingWheel: WheelInput | null = null;
let frameRequest = 0;

function send(msg: StreamInput): void {
  if (socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify(msg));
}

function retryLater(): void {
  retryTimer = setTimeout(connect, retryDelay);
  retryDelay = Math.min(retryDelay * 1.5, RETRY_MAX_MS);
}

function connect(): void {
  retryTimer = null;
  void openStream();
}

async function openStream(): Promise<void> {
  let url: string;
  try {
    url = await browserApi.streamUrl(props.tabId);
  } catch (err) {
    console.warn('[browser] stream socket failed to open:', err);
    if (!disposed) retryLater();
    return;
  }
  if (disposed) return;
  let ws: WebSocket;
  try {
    ws = new WebSocket(url);
  } catch (err) {
    console.warn('[browser] stream socket failed to open:', err);
    retryLater();
    return;
  }
  ws.binaryType = 'blob';
  ws.onopen = sendSize;
  ws.onmessage = (e: MessageEvent<string | Blob>) => {
    if (typeof e.data === 'string') {
      onServerMessage(e.data);
      return;
    }
    retryDelay = RETRY_FIRST_MS;
    nextFrame = e.data;
    void drawFrames();
  };
  ws.onclose = (e: CloseEvent) => {
    if (socket !== ws) return;
    socket = null;
    live.value = false;
    onKeyboard(false, null);
    if (disposed) return;
    if (e.code >= 4000 && e.code <= 4999) ended.value = true;
    void browser.refresh();
    if (!ended.value) retryLater();
  };
  socket = ws;
}

function onServerMessage(text: string): void {
  let msg: StreamServerMessage;
  try {
    msg = JSON.parse(text) as StreamServerMessage;
  } catch {
    console.error('[browser] unreadable stream message dropped, length:', text.length);
    return;
  }
  switch (msg.type) {
    case 'meta':
      if (!(msg.width > 0 && msg.height > 0)) {
        console.error('[browser] stream meta without a page size dropped:', msg);
        return;
      }
      retryDelay = RETRY_FIRST_MS;
      meta = msg;
      placeBox();
      emit('meta', msg);
      browser.patchTab(props.tabId, msg.url, msg.title);
      return;
    case 'closed':
      ended.value = true;
      socket?.close();
      return;
    case 'ping':
      return;
    case 'keyboard':
      onKeyboard(msg.open, msg.field);
      return;
    default:
      console.warn('[browser] unknown stream message ignored:', msg);
  }
}

function pageSize(): PageSize | null {
  if (meta) return meta;
  return frame ? { width: frame.width, height: frame.height } : null;
}

async function drawFrames(): Promise<void> {
  if (decoding) return;
  decoding = true;
  while (nextFrame && !disposed) {
    const blob = nextFrame;
    nextFrame = null;
    try {
      const bitmap = await createImageBitmap(blob);
      if (disposed) {
        bitmap.close();
        break;
      }
      frame?.close();
      frame = bitmap;
      draw();
      live.value = socket?.readyState === WebSocket.OPEN;
    } catch (err) {
      console.warn('[browser] frame decode failed:', err);
    }
  }
  decoding = false;
}

function draw(): void {
  const canvas = canvasRef.value;
  const ctx = canvas?.getContext('2d');
  if (!canvas || !ctx || !frame) return;
  const box = letterbox(canvas.width, canvas.height, frame);
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  ctx.drawImage(frame, box.x, box.y, box.width, box.height);
}

function sendSize(): void {
  const canvas = canvasRef.value;
  if (canvas) {
    send({
      type: 'size',
      width: canvas.clientWidth,
      height: canvas.clientHeight,
      scale: globalThis.devicePixelRatio || 1,
    });
  }
}

function queueSize(): void {
  if (sizeTimer) clearTimeout(sizeTimer);
  sizeTimer = setTimeout(() => {
    sizeTimer = null;
    sendSize();
  }, SIZE_SETTLE_MS);
}

function resize(): void {
  const canvas = canvasRef.value;
  if (!canvas) return;
  const ratio = globalThis.devicePixelRatio || 1;
  const width = Math.max(1, Math.round(canvas.clientWidth * ratio));
  const height = Math.max(1, Math.round(canvas.clientHeight * ratio));
  if (width === canvas.width && height === canvas.height) return;
  canvas.width = width;
  canvas.height = height;
  queueSize();
  draw();
  placeBox();
}

function pagePoint(e: { clientX: number; clientY: number }): PagePoint | null {
  const canvas = canvasRef.value;
  const page = pageSize();
  if (!canvas || !page) return null;
  const rect = canvas.getBoundingClientRect();
  return toPagePoint(e.clientX - rect.left, e.clientY - rect.top, rect.width, rect.height, page);
}

function mouse(
  event: MouseInput['event'],
  point: PagePoint,
  button: MouseButtonName,
  clickCount: number,
  mods: ModifierKeys,
): MouseInput {
  return {
    type: 'mouse',
    event,
    x: point.x,
    y: point.y,
    button,
    clickCount,
    modifiers: modifiersOf(mods),
  };
}

function flushPending(): void {
  if (frameRequest) cancelAnimationFrame(frameRequest);
  frameRequest = 0;
  if (pendingMove) send(pendingMove);
  if (pendingWheel) send(pendingWheel);
  pendingMove = null;
  pendingWheel = null;
}

function schedule(): void {
  if (!frameRequest) frameRequest = requestAnimationFrame(flushPending);
}

function queueWheel(point: PagePoint, deltaX: number, deltaY: number, modifiers: number): void {
  pendingWheel = {
    type: 'wheel',
    x: point.x,
    y: point.y,
    deltaX: deltaX + (pendingWheel?.deltaX ?? 0),
    deltaY: deltaY + (pendingWheel?.deltaY ?? 0),
    modifiers,
  };
  schedule();
}

function focusPage(): void {
  keysRef.value?.focus({ preventScroll: true });
}

function placeBox(): void {
  const canvas = canvasRef.value;
  const page = pageSize();
  const field = textField.value;
  if (!canvas || !page || !field) return;
  const box = letterbox(canvas.clientWidth, canvas.clientHeight, page);
  place.value = {
    left: `${box.x + field.x * box.scale}px`,
    top: `${box.y + field.y * box.scale}px`,
    width: `${field.width * box.scale}px`,
    height: `${field.height * box.scale}px`,
  };
}

function fromPage(e: Event): boolean {
  return e.target === canvasRef.value || e.target === keysRef.value;
}

const pasteBoxStyle = computed(() => {
  const box = pasteBox.value;
  if (!box) return undefined;
  return {
    left: `${box.left}px`,
    top: `${box.top}px`,
    width: `${PASTE_BOX_WIDTH}px`,
    height: `${PASTE_BOX_HEIGHT}px`,
    lineHeight: `${PASTE_BOX_HEIGHT}px`,
  };
});

function onKeyboard(
  open: boolean,
  field: Extract<StreamServerMessage, { type: 'keyboard' }>['field'],
): void {
  const keys = keysRef.value;
  const canvas = canvasRef.value;
  if (!keys || !canvas) return;
  const spot = pasteSpot;
  pasteSpot = null;
  const typing = rootRef.value?.contains(document.activeElement) ?? false;
  let next: TextFieldState | null = null;
  if (
    field &&
    field.id !== undefined &&
    (field.id === textField.value?.id || (typing && field.shown))
  ) {
    next = field;
  }
  if (!open || next) {
    pasteBox.value = null;
  } else if (typing && spot) {
    pasteBox.value = {
      left: Math.min(
        Math.max(spot.x - PASTE_BOX_WIDTH / 2, 0),
        Math.max(canvas.clientWidth - PASTE_BOX_WIDTH, 0),
      ),
      top: Math.min(
        Math.max(spot.y - PASTE_BOX_HEIGHT / 2, 0),
        Math.max(canvas.clientHeight - PASTE_BOX_HEIGHT, 0),
      ),
    };
  }
  if (typing && (!next || next.id !== textField.value?.id)) {
    keys.inputMode = open ? 'text' : 'none';
    focusPage();
  }
  textField.value = next;
  placeBox();
  if (typing && next) void nextTick(() => boxRef.value?.focus());
}

function onPointerDown(e: PointerEvent): void {
  if (!fromPage(e)) return;
  if (e.pointerType === 'touch') {
    if (!e.isPrimary && touch?.scrolling) return;
    displaced = touch;
    touch = {
      pointerId: e.pointerId,
      startX: e.clientX,
      startY: e.clientY,
      lastX: e.clientX,
      lastY: e.clientY,
      scrolling: false,
    };
    if (pagePoint(e)?.inside && !rootRef.value?.contains(document.activeElement)) focusPage();
    return;
  }
  touch = null;
  displaced = null;
  const point = pagePoint(e);
  if (!point?.inside) return;
  focusPage();
  canvasRef.value?.setPointerCapture(e.pointerId);
  pressedPointer = e.pointerId;
  lastPress = nextPress(lastPress, e.timeStamp, e.clientX, e.clientY, e.button);
  flushPending();
  send(mouse('mousePressed', point, buttonName(e.button), lastPress.count, e));
}

function onPointerMove(e: PointerEvent): void {
  if (!fromPage(e)) return;
  const point = pagePoint(e);
  if (!point) return;
  if (e.pointerType !== 'touch') {
    pendingMove = mouse('mouseMoved', point, heldButton(e.buttons), 0, e);
    schedule();
    return;
  }
  if (touch?.pointerId !== e.pointerId) {
    if (
      displaced?.pointerId !== e.pointerId ||
      Math.hypot(e.clientX - displaced.startX, e.clientY - displaced.startY) < TAP_SLOP_PX
    )
      return;
    touch = displaced;
  }
  if (
    !touch.scrolling &&
    Math.hypot(e.clientX - touch.startX, e.clientY - touch.startY) < TAP_SLOP_PX
  )
    return;
  touch.scrolling = true;
  displaced = null;
  pasteBox.value = null;
  const canvas = canvasRef.value;
  const page = pageSize();
  if (!canvas || !page) return;
  const { scale } = letterbox(canvas.clientWidth, canvas.clientHeight, page);
  queueWheel(point, (touch.lastX - e.clientX) / scale, (touch.lastY - e.clientY) / scale, 0);
  touch.lastX = e.clientX;
  touch.lastY = e.clientY;
}

function sendTap(e: MouseEvent): void {
  const point = pagePoint(e);
  if (!point?.inside) return;
  if (e.target !== keysRef.value) {
    const canvas = canvasRef.value;
    if (canvas) {
      const rect = canvas.getBoundingClientRect();
      pasteSpot = { x: e.clientX - rect.left, y: e.clientY - rect.top };
    }
  }
  flushPending();
  send(mouse('mouseMoved', point, 'none', 0, e));
  send(mouse('mousePressed', point, 'left', 1, e));
  send({ ...mouse('mouseReleased', point, 'left', 1, e), touch: true });
}

function onPointerUp(e: PointerEvent): void {
  if (e.pointerType === 'touch') {
    if (touch?.pointerId !== e.pointerId) return;
    const tapped = !touch.scrolling;
    touch = null;
    if (!tapped) return;
    sendTap(e);
    return;
  }
  if (e.pointerId !== pressedPointer || !lastPress) return;
  pressedPointer = null;
  const point = pagePoint(e);
  flushPending();
  if (point) send(mouse('mouseReleased', point, buttonName(lastPress.button), lastPress.count, e));
}

function onClick(e: MouseEvent): void {
  if (!fromPage(e)) return;
  if (!touch || touch.scrolling) return;
  if (Math.hypot(e.clientX - touch.startX, e.clientY - touch.startY) >= TAP_SLOP_PX) return;
  touch = null;
  sendTap(e);
}

function onPointerCancel(e: PointerEvent): void {
  if (e.pointerType === 'touch') {
    if (touch?.pointerId === e.pointerId) touch = null;
  } else onPointerUp(e);
}

function onWheel(e: WheelEvent): void {
  const page = pageSize();
  const point = pagePoint(e);
  if (!page || !point) return;
  e.preventDefault();
  queueWheel(
    point,
    wheelPixels(e.deltaX, e.deltaMode, page.height),
    wheelPixels(e.deltaY, e.deltaMode, page.height),
    modifiersOf(e),
  );
}

function onKey(e: KeyboardEvent, event: KeyInput['event']): void {
  if (e.key === 'F6') return;
  e.stopPropagation();
  if (e.isComposing || e.keyCode === 229) return;
  const loose = event === 'keyDown' ? keylessText(e) : null;
  if (loose !== null) {
    e.preventDefault();
    sendText(loose);
    return;
  }
  const id = e.code || e.key;
  if (event === 'keyUp') {
    if (!held.delete(id)) return;
  } else if (isPasteShortcut(e)) {
    return;
  }
  e.preventDefault();
  const msg = keyMessage(event, e);
  if (event === 'keyDown') held.set(id, msg);
  send(msg);
}

function releaseKeys(): void {
  for (const down of held.values()) send({ ...down, event: 'keyUp', text: null, modifiers: 0 });
  held.clear();
}

function onBlur(): void {
  releaseKeys();
  if (keysRef.value) keysRef.value.inputMode = 'none';
}

function clearKeys(): void {
  if (keysRef.value) keysRef.value.value = '';
}

function onInput(): void {
  const text = keysRef.value?.value;
  if (composing || !text) return;
  sendText(text);
  clearKeys();
}

function onCompositionStart(): void {
  composing = true;
}

function onCompositionEnd(e: CompositionEvent): void {
  composing = false;
  if (e.data) sendText(e.data);
  clearKeys();
}

function onPaste(e: ClipboardEvent): void {
  e.preventDefault();
  const text = e.clipboardData?.getData('text/plain');
  if (text) sendText(text);
}

function textParts(text: string): string[] {
  const chars = Array.from(text);
  const parts: string[] = [];
  for (let i = 0; i < chars.length; i += TEXT_MAX) {
    parts.push(chars.slice(i, i + TEXT_MAX).join(''));
  }
  return parts.length > 0 ? parts : [''];
}

function sendText(text: string): void {
  for (const part of textParts(text)) {
    send({ type: 'text', text: part });
  }
}

function sendEdit(change: { start: number; end: number | null; text: string }): number {
  const id = textField.value?.id;
  if (id === undefined) return editSeq;
  let start = change.start;
  let end: number | null = change.end;
  for (const part of textParts(change.text)) {
    send({ type: 'edit', id, seq: ++editSeq, start, end, text: part });
    start += part.length;
    end = start;
  }
  return editSeq;
}

onMounted(() => {
  const canvas = canvasRef.value;
  if (canvas) {
    resize();
    observer = new ResizeObserver(resize);
    observer.observe(canvas);
    canvas.addEventListener('wheel', onWheel, { passive: false });
  }
  connect();
});

onBeforeUnmount(() => {
  releaseKeys();
  disposed = true;
  if (retryTimer) clearTimeout(retryTimer);
  if (sizeTimer) clearTimeout(sizeTimer);
  if (frameRequest) cancelAnimationFrame(frameRequest);
  observer?.disconnect();
  canvasRef.value?.removeEventListener('wheel', onWheel);
  const ws = socket;
  socket = null;
  ws?.close();
  frame?.close();
  frame = null;
});

defineExpose({ focusPage });
</script>

<template>
  <div
    ref="rootRef"
    class="browser-view"
    role="application"
    aria-label="Live page"
    @pointerdown="onPointerDown"
    @pointermove="onPointerMove"
    @pointerup="onPointerUp"
    @pointercancel="onPointerCancel"
    @click="onClick"
    @keydown="onKey($event, 'keyDown')"
    @keyup="onKey($event, 'keyUp')"
  >
    <canvas
      ref="canvasRef"
      class="browser-view__canvas"
      @mousedown.prevent
      @contextmenu.prevent
    />
    <textarea
      ref="keysRef"
      class="browser-view__keys"
      :class="{ 'browser-view__keys--paste': pasteBox }"
      :style="pasteBoxStyle"
      aria-label="Type into the page"
      inputmode="none"
      autocomplete="off"
      autocorrect="off"
      autocapitalize="off"
      spellcheck="false"
      @blur="onBlur"
      @input="onInput"
      @compositionstart="onCompositionStart"
      @compositionend="onCompositionEnd"
      @paste="onPaste"
      @wheel="onWheel"
    />
    <PageTextBox
      v-if="textField"
      :key="textField.id"
      ref="boxRef"
      :field="textField"
      :place="place"
      :edit="sendEdit"
      @blur="releaseKeys"
    />
    <p v-if="ended" class="browser-view__note">This tab closed.</p>
    <LoadingSkeleton
      v-else-if="!live"
      class="browser-view__loading"
      :rows="5"
      label="Connecting to the page"
    />
  </div>
</template>

<style scoped lang="scss">
.browser-view {
  position: relative;
  width: 100%;
  height: 100%;
  overflow: clip;
}

.browser-view__canvas {
  display: block;
  width: 100%;
  height: 100%;
  touch-action: none;
}

.browser-view__keys {
  position: absolute;
  top: 0;
  left: 0;
  width: 1px;
  height: 1px;
  padding: 0;
  border: 0;
  opacity: 0;
  resize: none;
  font-size: 16px;
  caret-color: transparent;
  pointer-events: none;
}

.browser-view__keys--paste {
  opacity: 1;
  color: transparent;
  background-color: transparent;
  outline: none;
  pointer-events: auto;
  touch-action: none;
  overflow: hidden;
  text-align: center;
}

.browser-view__loading {
  position: absolute;
  inset: 0;
  padding: 24px;
}

.browser-view__note {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  margin: 0;
  color: var(--muted);
}
</style>
