<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { ConfigType } from '@chalie/shared';
import { conversation as convoApi } from '../../api/conversation';
import type { ConversationThread } from '../../api/conversation';
import type { Project } from '../../api/projects';
import { useSessionStore } from '../../stores/session';
import { quotePreview } from '../../utils/quoteBlocks';

const props = defineProps<{ project: Project }>();

const session = useSessionStore();

const wrapRef = ref<HTMLElement | null>(null);
const triggerRef = ref<HTMLButtonElement | null>(null);
const menuRef = ref<HTMLElement | null>(null);
const menuOpen = ref(false);

const threads = ref<ConversationThread[]>([]);
const hasMore = ref(false);
const loadingMore = ref(false);
const loaded = ref(false);

const PAGE_SIZE = 10;

function closeMenu(): void {
  menuOpen.value = false;
}

async function openMenu(): Promise<void> {
  threads.value = [];
  hasMore.value = false;
  loaded.value = false;
  menuOpen.value = true;
  try {
    await readPage(0);
  } finally {
    loaded.value = true;
  }
  await focusFirstItem();
}

function toggleMenu(): void {
  if (menuOpen.value) {
    closeMenu();
    return;
  }
  void openMenu();
}

async function readPage(offset: number): Promise<void> {
  const page = await convoApi.threads(PAGE_SIZE, offset, undefined, ConfigType.USER, false, props.project.id);
  threads.value = [...threads.value, ...page.threads];
  hasMore.value = page.has_more;
}

async function showOlder(): Promise<void> {
  if (loadingMore.value) return;
  loadingMore.value = true;
  try {
    await readPage(threads.value.length);
  } finally {
    loadingMore.value = false;
  }
}

function isCurrent(thread: ConversationThread): boolean {
  return (
    session.panelThreadId === thread.thread_id &&
    session.panelType === (thread.type ?? ConfigType.USER)
  );
}

function openThread(thread: ConversationThread): void {
  closeMenu();
  session.openThreadPanel(thread.thread_id as number, thread.type ?? ConfigType.USER);
}

watch(
  () => [session.panelThreadId, session.panelType],
  () => {
    if (menuOpen.value) closeMenu();
  },
);

function title(thread: ConversationThread): string {
  return thread.gist?.trim() || quotePreview(thread.preview) || 'Thread';
}

async function focusFirstItem(): Promise<void> {
  await nextTick();
  menuRef.value?.querySelector<HTMLElement>('[role="menuitem"]:not(:disabled)')?.focus();
}

async function onMenuKeydown(e: KeyboardEvent): Promise<void> {
  if (e.key === 'Escape') {
    e.stopPropagation();
    closeMenu();
    triggerRef.value?.focus();
    return;
  }
  if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
  e.preventDefault();
  const items = Array.from(menuRef.value?.querySelectorAll<HTMLElement>('[role="menuitem"]:not(:disabled)') ?? []);
  const at = items.indexOf(document.activeElement as HTMLElement);
  const step = e.key === 'ArrowDown' ? 1 : -1;
  items[(at + step + items.length) % items.length]?.focus();
}

function onDocumentClick(e: MouseEvent): void {
  const wrap = wrapRef.value;
  if (menuOpen.value && !(wrap && e.composedPath().includes(wrap))) closeMenu();
}

onMounted(() => document.addEventListener('click', onDocumentClick));
onBeforeUnmount(() => document.removeEventListener('click', onDocumentClick));
</script>

<template>
  <div ref="wrapRef" class="project-threads">
    <button
      ref="triggerRef"
      type="button"
      class="project-threads__chip"
      :style="{ background: `var(--project-${project.colour})` }"
      :aria-label="`Threads in project ${project.name}`"
      aria-haspopup="menu"
      :aria-expanded="menuOpen"
      @click.stop="toggleMenu"
    >
      {{ project.name }}
    </button>

    <div
      v-if="menuOpen"
      ref="menuRef"
      class="project-threads__menu"
      role="menu"
      :aria-label="`Threads in ${project.name}`"
      @keydown="onMenuKeydown"
    >
      <p v-if="loaded && !threads.length" class="project-threads__empty">No threads here.</p>
      <button
        v-for="thread in threads"
        :key="`${thread.type}:${thread.thread_id}`"
        type="button"
        role="menuitem"
        class="project-threads__item"
        :class="{ 'project-threads__item--current': isCurrent(thread) }"
        :data-thread-id="thread.thread_id"
        :aria-current="isCurrent(thread) ? 'true' : undefined"
        @click="openThread(thread)"
      >
        {{ title(thread) }}
      </button>
      <button
        v-if="hasMore"
        type="button"
        class="project-threads__older"
        :disabled="loadingMore"
        @click="showOlder"
      >
        Show older
      </button>
    </div>
  </div>
</template>

<style scoped lang="scss">
.project-threads {
  position: relative;
  flex-shrink: 0;
  min-width: 0;
}

.project-threads__chip {
  display: block;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  padding: 2px var(--space-sm);
  border-radius: var(--radius);
  color: var(--text);
  font: 500 var(--fs-mono) var(--font-ui);
  cursor: pointer;
}

.project-threads__chip:hover {
  filter: brightness(0.96);
}

.project-threads__menu {
  position: absolute;
  top: 100%;
  left: 0;
  z-index: 200;
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin-top: 6px;
  padding: var(--space-xs);
  min-width: 200px;
  max-width: min(320px, 80vw);
  max-height: 60vh;
  overflow-y: auto;
  background: var(--surface-2);
  border-radius: var(--radius);
}

.project-threads__item {
  display: block;
  width: 100%;
  padding: 6px var(--space-sm);
  border-radius: var(--radius);
  background: transparent;
  color: var(--text);
  font:
    400 var(--fs-body) var(--font-ui);
  text-align: left;
  cursor: pointer;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.project-threads__item:hover {
  background: var(--cell);
}

.project-threads__item--current {
  background: var(--cell);
  font-weight: 600;
}

.project-threads__older {
  align-self: center;
  height: 28px;
  padding: 0 10px;
  border-radius: 4px;
  background: transparent;
  color: var(--muted);
  font: 500 var(--fs-mono) var(--font-ui);

  &:disabled {
    opacity: 0.5;
  }
}

.project-threads__empty {
  margin: 0;
  padding: 6px var(--space-sm);
  color: var(--muted);
  font:
    400 var(--fs-body) var(--font-ui);
}
</style>
