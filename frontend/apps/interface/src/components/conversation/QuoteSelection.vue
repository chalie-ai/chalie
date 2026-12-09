<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from 'vue';
import { QUOTE_BLOCK_EVENT, type QuoteBlockEventDetail } from '../../utils/quoteBlocks';

const GAP = 8;
const SETTLE_MS = 150;

const mode = ref<'idle' | 'bar' | 'reply'>('idle');
const quote = ref('');
const reply = ref('');
const pos = ref<Partial<Record<'top' | 'bottom' | 'left' | 'width', number>> | null>(null);
const barRef = ref<HTMLElement | null>(null);
const popRef = ref<HTMLElement | null>(null);
const inputRef = ref<HTMLInputElement | null>(null);

let range: Range | null = null;
let dockId = '';
let pressed = false;
let timer: ReturnType<typeof setTimeout> | undefined;
const dockObserver = new ResizeObserver(() => place());

const style = computed(() =>
  pos.value
    ? Object.fromEntries(Object.entries(pos.value).map(([key, px]) => [key, `${px}px`]))
    : { visibility: 'hidden' as const },
);

function elementOf(node: Node): Element | null {
  return node instanceof Element ? node : node.parentElement;
}

function readSelection(): { text: string; range: Range; dockId: string } | null {
  const sel = document.getSelection();
  if (!sel || sel.isCollapsed || !sel.rangeCount) return null;
  const r = sel.getRangeAt(0);
  const start = elementOf(r.startContainer);
  const bubble = start?.closest('.speech-form--chalie');
  if (!bubble || !start?.closest('.speech-form__text')) return null;
  const dock = bubble.closest<HTMLElement>('[data-quote-dock]')?.dataset.quoteDock;
  if (!dock) return null;
  if (!bubble.contains(r.endContainer)) {
    const beyond = document.createRange();
    beyond.setStart(bubble, bubble.childNodes.length);
    beyond.setEnd(r.endContainer, r.endOffset);
    if (beyond.toString().trim()) return null;
    const cut = r.cloneRange();
    cut.setEnd(bubble, bubble.childNodes.length);
    sel.removeAllRanges();
    sel.addRange(cut);
  }
  const text = sel.toString().trim();
  return text ? { text, range: sel.getRangeAt(0).cloneRange(), dockId: dock } : null;
}

function reset(): void {
  clearTimeout(timer);
  dockObserver.disconnect();
  mode.value = 'idle';
  pos.value = null;
  range = null;
}

function pin(): boolean {
  const dock = document.getElementById(dockId);
  const inner = dock?.querySelector('.input-dock__inner');
  const first = inner?.firstElementChild?.getBoundingClientRect();
  const last = inner?.lastElementChild?.getBoundingClientRect();
  if (!dock || !first || !last || !last.right) return false;
  const top = dock.getBoundingClientRect().top + Number.parseFloat(getComputedStyle(dock).paddingTop);
  const height = document.documentElement.clientHeight;
  const view = globalThis.visualViewport;
  const keyboard = view ? height - view.offsetTop - view.height : 0;
  const bottom = Math.max(height - top, keyboard) + GAP;
  pos.value = { bottom, left: first.left, width: last.right - first.left };
  return true;
}

function place(): void {
  if (mode.value === 'reply' && pin()) return;
  const el = mode.value === 'reply' ? popRef.value : barRef.value;
  const rect = range?.getBoundingClientRect();
  if (!el || !rect || (!rect.width && !rect.height)) return;
  const { offsetWidth: w, offsetHeight: h } = el;
  const above = rect.top - GAP - h;
  const top = above >= GAP ? above : Math.min(rect.bottom + GAP, innerHeight - h - GAP);
  const left = Math.min(Math.max(rect.left + rect.width / 2 - w / 2, GAP), innerWidth - w - GAP);
  pos.value = { top, left };
}

function evaluate(): void {
  if (mode.value === 'reply') return;
  const found = readSelection();
  if (!found) return reset();
  ({ range, dockId } = found);
  quote.value = found.text;
  mode.value = 'bar';
  void nextTick(place);
}

function schedule(ms: number): void {
  clearTimeout(timer);
  timer = setTimeout(evaluate, ms);
}

async function openReply(): Promise<void> {
  reply.value = '';
  mode.value = 'reply';
  pos.value = null;
  await nextTick();
  const dock = document.getElementById(dockId);
  if (dock) dockObserver.observe(dock);
  place();
  await nextTick();
  inputRef.value?.focus();
}

function commit(): void {
  const detail: QuoteBlockEventDetail = {
    dockId,
    block: { quote: quote.value, reply: reply.value.trim() },
  };
  reset();
  document.getSelection()?.removeAllRanges();
  document.dispatchEvent(new CustomEvent(QUOTE_BLOCK_EVENT, { detail }));
}

function onReplyKeydown(e: KeyboardEvent): void {
  if (e.key === 'Escape') {
    e.stopPropagation();
    reset();
    return;
  }
  if (e.key !== 'Enter' || e.isComposing) return;
  e.preventDefault();
  commit();
}

function onPointerDown(e: PointerEvent): void {
  const path = e.composedPath();
  if ([barRef.value, popRef.value].some((el) => el && path.includes(el))) return;
  pressed = true;
  if (mode.value !== 'idle') reset();
}

function onPointerUp(): void {
  if (!pressed) return;
  pressed = false;
  schedule(0);
}

function onSelectionChange(): void {
  if (!pressed && mode.value !== 'reply') schedule(SETTLE_MS);
}

function onViewportChange(): void {
  if (mode.value !== 'idle') place();
}

onMounted(() => {
  document.addEventListener('pointerdown', onPointerDown, true);
  document.addEventListener('pointerup', onPointerUp, true);
  document.addEventListener('pointercancel', onPointerUp, true);
  document.addEventListener('selectionchange', onSelectionChange);
  document.addEventListener('scroll', onViewportChange, { capture: true, passive: true });
  globalThis.addEventListener('resize', onViewportChange);
  globalThis.visualViewport?.addEventListener('resize', onViewportChange);
  globalThis.visualViewport?.addEventListener('scroll', onViewportChange);
});

onBeforeUnmount(() => {
  clearTimeout(timer);
  dockObserver.disconnect();
  document.removeEventListener('pointerdown', onPointerDown, true);
  document.removeEventListener('pointerup', onPointerUp, true);
  document.removeEventListener('pointercancel', onPointerUp, true);
  document.removeEventListener('selectionchange', onSelectionChange);
  document.removeEventListener('scroll', onViewportChange, { capture: true });
  globalThis.removeEventListener('resize', onViewportChange);
  globalThis.visualViewport?.removeEventListener('resize', onViewportChange);
  globalThis.visualViewport?.removeEventListener('scroll', onViewportChange);
});
</script>

<template>
  <Teleport to="body">
    <div
      v-if="mode === 'bar'"
      ref="barRef"
      class="quote-bar"
      :style="style"
      @pointerdown.prevent
      @mousedown.prevent
    >
      <button type="button" class="quote-bar__btn" @click="openReply">
        <Icon name="quote" :size="16" />
        Quote
      </button>
    </div>
    <div
      v-else-if="mode === 'reply'"
      ref="popRef"
      class="quote-pop"
      role="dialog"
      aria-label="Reply to the quote"
      :style="style"
    >
      <p class="quote-pop__quote">{{ quote }}</p>
      <input
        ref="inputRef"
        v-model="reply"
        class="quote-pop__input"
        type="text"
        aria-label="Reply"
        placeholder="Reply…"
        @keydown="onReplyKeydown"
      />
    </div>
  </Teleport>
</template>

<style scoped lang="scss">
.quote-bar,
.quote-pop {
  position: fixed;
  z-index: 1150;
  padding: var(--space-xs);
  border-radius: 8px;
  background: var(--surface);
}

.quote-bar__btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: var(--control-h);
  padding: 0 12px;
  border-radius: 6px;
  background: none;
  color: var(--text);
  font-weight: 600;
  cursor: pointer;

  &:hover {
    background: var(--surface-2);
  }
}

.quote-pop {
  display: flex;
  flex-direction: column;
  gap: var(--space-md);
  width: min(360px, calc(100vw - 16px));
  padding: var(--space-md);
  background: var(--surface-2);
}

[data-theme='light'] .quote-pop {
  background: var(--surface);
  box-shadow: 0 8px 26px rgb(14 11 16 / 0.12);
}

.quote-pop__quote {
  display: -webkit-box;
  -webkit-line-clamp: 2;
  line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
  margin: 0;
  padding-left: 10px;
  border-left: 2px solid color-mix(in srgb, var(--muted) 40%, transparent);
  color: var(--muted);
  white-space: pre-wrap;
  overflow-wrap: break-word;
  line-height: 1.45;
}

.quote-pop__input {
  width: 100%;

  &:focus-visible {
    outline: none;
  }
}
</style>
