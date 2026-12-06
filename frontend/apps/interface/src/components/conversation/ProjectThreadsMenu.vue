<!-- The thread's project as a header control. A thread filed under nothing
     offers nothing here — no placeholder and no way back to the list (the
     thread sidebar's toggle in the same header is that way). Clicking the
     project's name hangs a menu under it: the other threads of THAT project,
     the newest ten first, "Show older" listing the next ten above — the very
     read and paging the home list's project group does (`/api/threads/all` with
     the project and its archived flag). The thread already open is marked
     current; choosing another opens it in the panel this header belongs to, and
     the menu goes with it.

     Opening and closing follow the thread's own menu (ThreadMenu.vue) and
     InputDock's model menu: the trigger toggles, a click outside is read from
     the click's own path (choosing a row opens a thread, which re-renders the
     menu mid-click — by then the row clicked is no longer in the page, but its
     path still names this wrap), and Escape stops here: it closes the menu and
     hands focus back to the trigger, never reaching the panel's Escape, which
     would close the thread. -->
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

/** The threads the menu lists, oldest read first — the same newest-first page
 *  order the home list reads, shown top-down here. */
const threads = ref<ConversationThread[]>([]);
/** More pages are out: the newest ten are listed and the project holds more. */
const hasMore = ref(false);
/** A page is in flight, and "Show older" is disabled while it is. */
const loadingMore = ref(false);
/** The read came back, with nothing in it. */
const loaded = ref(false);

/** A page at a time, exactly as the home list's project groups page themselves. */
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

/** One page of this project's threads: `not archived`, filed under this project,
 *  the same call a home-list group of the same project makes. */
async function readPage(offset: number): Promise<void> {
  const page = await convoApi.threads(PAGE_SIZE, offset, undefined, ConfigType.USER, false, props.project.id);
  threads.value = [...threads.value, ...page.threads];
  hasMore.value = page.has_more;
}

/** "Show older": the next ten, below the ones already listed. */
async function showOlder(): Promise<void> {
  if (loadingMore.value) return;
  loadingMore.value = true;
  try {
    await readPage(threads.value.length);
  } finally {
    loadingMore.value = false;
  }
}

/** The thread open in the panel this header belongs to: its row is the current
 *  one, and that row is what a person is already reading. */
function isCurrent(thread: ConversationThread): boolean {
  return (
    session.panelThreadId === thread.turn_id &&
    session.panelType === (thread.type ?? ConfigType.USER)
  );
}

/** Choose a row: open that thread in this panel, and put the menu away — the
 *  panel now holds what the menu pointed at. */
function openThread(thread: ConversationThread): void {
  closeMenu();
  session.openThreadPanel(thread.turn_id as number, thread.type ?? ConfigType.USER);
}

// The panel moving to another thread closes the menu, however it moved: a row
// of this menu, the sidebar, a search hit, or a schedule.
watch(
  () => [session.panelThreadId, session.panelType],
  () => {
    if (menuOpen.value) closeMenu();
  },
);

/** A thread's one-line name, as the list names it: its gist, else the first
 *  line of its preview. */
function title(thread: ConversationThread): string {
  return thread.gist?.trim() || quotePreview(thread.preview) || 'Thread';
}

async function focusFirstItem(): Promise<void> {
  await nextTick();
  menuRef.value?.querySelector<HTMLElement>('[role="menuitem"]:not(:disabled)')?.focus();
}

/** Escape closes the menu and returns focus to the trigger, and stops there:
 *  the panel's own Escape closes the thread. Arrows walk the rows. */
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

/** Where a click landed, read from the click's own path: choosing a row opens a
 *  thread and the watch above closes the menu, so by the time the click reaches
 *  the document the row clicked is gone from the page — its path still names
 *  this wrap. */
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
        :key="`${thread.type}:${thread.turn_id}`"
        type="button"
        role="menuitem"
        class="project-threads__item"
        :class="{ 'project-threads__item--current': isCurrent(thread) }"
        :data-turn-id="thread.turn_id"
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
// The chip is the label the head used to wear for the project — same fill, same
// type — now a control.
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

// Hung under the chip, left-aligned with it (the head's left edge), on the next
// fill up from the panel's surface — the thread menu's treatment.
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

// The thread already open: it is where the reader is, so it is named as the
// current one rather than another row to reach for.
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
