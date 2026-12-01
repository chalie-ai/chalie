<!-- The thread list: every person's thread, one collapsed row each, newest at
     the bottom like a chat. The page opens scrolled to the bottom, and the next
     older page loads above as the reader nears the top. Its tabs show the active
     threads or the archived ones, never both.
     Rendering is delegated entirely to the DOM contract — this component
     registers the list as a surface and upserts fetched threads
     through it; it holds no thread data itself. -->
<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { ConfigType, LoadingSkeleton } from '@chalie/shared';
import { conversation as convoApi } from '../../api/conversation';
import { useSessionStore } from '../../stores/session';
import {
  clearSurfaceContainer,
  registerSurface,
  unregisterSurface,
  upsertTurnToSurfaces,
  nextTicket,
  THREAD_LIST_SURFACE_ID,
} from '../../utils/turnDom';
import ThreadRow from './ThreadRow.vue';

const PAGE_SIZE = 10;

const session = useSessionStore();

const turnsRef = ref<HTMLElement | null>(null);
// Whether any row is on the list; the empty note shows only once the first
// load has landed with none.
const hasRows = ref(false);
const loaded = ref(false);

// D17 — the pagination cursor (offset/hasMore) is UI-local, owned here.
const offset = ref(0);
const hasMoreRef = ref(true);

async function _fetchPage(pageOffset: number): Promise<number> {
  const archived = session.listArchived;
  const { threads, has_more } = await convoApi.threads(PAGE_SIZE, pageOffset, undefined, ConfigType.USER, archived);
  if (archived !== session.listArchived) return 0; // the other tab's page: drop it
  hasMoreRef.value = has_more;
  if (!threads.length) return 0;

  const ids = threads.map((t) => t.turn_id).filter((id): id is number => id != null);
  if (!ids.length) return threads.length;

  // Ticketed: a running turn in this page can settle while the read is out,
  // and its settle must not be repainted by this older snapshot (see turnDom's
  // `UpsertOptions.ticket`).
  const ticket = nextTicket();
  const { blocks } = await convoApi.batch(ids, ConfigType.USER);
  for (const block of blocks) {
    upsertTurnToSurfaces(block, ConfigType.USER, { ticket });
  }
  return threads.length;
}

/** Registered with the session store (D17) — the store keeps `historyLoading`
 *  and the AuthError handling, this owns the cursor. */
async function _loadRecent(): Promise<void> {
  let archived: boolean;
  do {
    archived = session.listArchived;
    offset.value = 0;
    hasMoreRef.value = true;
    offset.value = await _fetchPage(0);
  } while (archived !== session.listArchived); // the tab changed while it loaded
}

// The list reads bottom-up, so the page opens at its bottom and a row that
// belongs there is kept in view.
function _scrollToBottom(): void {
  window.scrollTo({ top: document.documentElement.scrollHeight, behavior: 'instant' });
}

// The bottom of the page is in view: within 150px of it.
function _atBottom(): boolean {
  return window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 150;
}

// The top of the page is in view: within 150px of it, or the page is too short
// to scroll at all (no scroll event will ever come to reach it).
function _topInView(): boolean {
  const scrollable = document.documentElement.scrollHeight > window.innerHeight + 100;
  return !scrollable || window.scrollY < 150;
}

// Older threads load above the oldest one shown: while the top is in view and
// more remain, fetch the next page and push the reader back down past the rows
// that appeared above, so their place in the list is kept. Never while a thread
// is open: the list is hidden then, so its top only looks in view.
let _paginating = false;

async function _onScrollPaginate(): Promise<void> {
  if (_paginating) return;
  _paginating = true;
  try {
    while (hasMoreRef.value && !session.historyLoading && !session.threadOpen && _topInView()) {
      const prevHeight = document.documentElement.scrollHeight;
      const prevScrollY = window.scrollY;
      const count = await _fetchPage(offset.value);
      if (!count) break;
      offset.value += count;
      await nextTick();
      const added = document.documentElement.scrollHeight - prevHeight;
      if (added > 0) window.scrollTo({ top: prevScrollY + added, behavior: 'instant' });
    }
  } finally {
    _paginating = false;
  }
}

// Whether the reader is at the bottom: followed when a thread appears there.
let _stuck = true;

function _onScroll(): void {
  // While a thread is open the list is hidden, so the scroll position says
  // nothing about where the reader is on it.
  if (!session.threadOpen) _stuck = _atBottom();
  void _onScrollPaginate();
}

// Hiding the list for an open thread drops the page to the thread's height and
// the scroll to the top: keep the reader's place on the list (read before the
// list hides) and put it back once the list shows again.
let _listScrollY = 0;
watch(
  () => session.threadOpen,
  async (isOpen) => {
    if (isOpen) {
      _listScrollY = window.scrollY;
      return;
    }
    await nextTick();
    window.scrollTo(0, _listScrollY);
    _stuck = _atBottom();
    void _onScrollPaginate();
  },
);

// A tab switch empties the list and loads the other tab's first page.
watch(
  () => session.listArchived,
  async () => {
    if (turnsRef.value) clearSurfaceContainer(turnsRef.value);
    hasRows.value = false;
    _stuck = true;
    void session.refreshArchivedCount();
    await session.loadRecentConversation();
    await nextTick();
    _scrollToBottom();
    void _onScrollPaginate();
  },
);

// turnDom dispatches 'turn-upserted' after every render (load, live refetch):
// track whether the list has any row.
function onTurnUpserted(): void {
  const c = turnsRef.value;
  if (!c) return;
  hasRows.value = c.querySelector('[data-turn-id]') !== null;
  // A new thread, or one that just gained a message, moves to the bottom: keep
  // it in view for a reader already there.
  if (_stuck && !session.threadOpen) _scrollToBottom();
}

onMounted(async () => {
  if (turnsRef.value) {
    registerSurface({
      id: THREAD_LIST_SURFACE_ID,
      type: ConfigType.USER,
      container: turnsRef.value,
      component: ThreadRow,
      order: 'activity',
      // A thread is listed under the tab that matches it; an archive change
      // or new activity moves it off the other. The archived count moves with
      // it: when a listed thread leaves, or a working one joins.
      keeps: (block) => {
        const keep = !!block.archived === session.listArchived;
        const listed = turnsRef.value?.querySelector(`[data-turn-id="${block.turn_id}"]`) != null;
        if (keep ? !listed && block.working : listed) void session.refreshArchivedCount();
        return keep;
      },
    });
  }

  document.addEventListener('turn-upserted', onTurnUpserted);

  session.registerHistoryLoader(_loadRecent);
  void session.refreshArchivedCount();
  await session.loadRecentConversation();
  loaded.value = true;

  await nextTick();
  _scrollToBottom();
  _stuck = true;

  window.addEventListener('scroll', _onScroll, { passive: true });
  void _onScrollPaginate();
});

onBeforeUnmount(() => {
  window.removeEventListener('scroll', _onScroll);
  document.removeEventListener('turn-upserted', onTurnUpserted);
  unregisterSurface(THREAD_LIST_SURFACE_ID);
});
</script>

<template>
  <main id="conversationFeed" class="conversation-spine thread-list">
    <div class="thread-list__head">
      <h2 class="thread-list__title">Threads</h2>
      <div class="thread-list__tabs" role="group" aria-label="Show">
        <button type="button" :aria-pressed="!session.listArchived" @click="session.showList(false)">Active</button>
        <button type="button" :aria-pressed="session.listArchived" @click="session.showList(true)">
          Archived · {{ session.archivedCount }}
        </button>
      </div>
    </div>

    <div ref="turnsRef" class="conversation-spine__turns thread-list__rows" />

    <p v-if="loaded && !hasRows && !session.historyLoading" class="thread-list__empty">
      {{ session.listArchived ? 'Nothing archived.' : 'No threads yet. Say something below to start one.' }}
    </p>

    <LoadingSkeleton v-if="session.historyLoading" class="history-loader" :rows="6" label="Loading threads" />
  </main>
</template>

<style scoped lang="scss">
.thread-list__head,
.thread-list__rows,
.thread-list__empty,
.history-loader {
  width: 100%;
  max-width: min(92%, 760px);
  margin-inline: auto;
}

.thread-list__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: var(--space-md);
}

.thread-list__title {
  margin: 0;
  font: 600 20px/1.2 var(--font-ui);
}

.thread-list__tabs {
  display: inline-flex;
  gap: 2px;

  button {
    height: 28px;
    padding: 0 10px;
    font: 500 var(--fs-mono) / 1 var(--font-mono);
    color: var(--muted);
    border-radius: 4px;

    &[aria-pressed='true'] {
      background: var(--surface-2);
      color: var(--text);
    }
  }
}

.thread-list__rows {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.thread-list__empty {
  color: var(--muted);
  text-align: center;
  padding: var(--space-xl) 0;
}

.history-loader {
  padding: 12px 0;
}
</style>
