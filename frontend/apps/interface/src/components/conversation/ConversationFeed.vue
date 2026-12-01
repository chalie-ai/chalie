<!-- The thread list groups every thread under its project — Uncategorised first,
     then each project A–Z — each group folding under its header and paging
     itself (ThreadGroup.vue). The page opens scrolled to the bottom; its tabs
     show the active threads or the archived ones, never both. It holds no
     thread data itself. -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { LoadingSkeleton } from '@chalie/shared';
import type { ConversationTurnBlock } from '../../api/conversation';
import { useSessionStore } from '../../stores/session';
import { useProjectsStore } from '../../stores/projects';
import ThreadGroup from './ThreadGroup.vue';

const session = useSessionStore();
const projects = useProjectsStore();

// Uncategorised first, then one group per project — `list` is already sorted A–Z.
const groups = computed(() => [
  { key: 'none', projectId: null, title: 'Uncategorised', colour: null },
  ...projects.list.map((p) => ({ key: String(p.id), projectId: p.id, title: p.name, colour: p.colour })),
]);

const groupsRef = ref<HTMLElement | null>(null);
const groupRefs = ref<InstanceType<typeof ThreadGroup>[]>([]);
// Whether any row is on the list; the empty note shows only once the first
// load has landed with none.
const hasRows = ref(false);
const loaded = ref(false);

/** A block one of the groups claimed for its project, before it renders. A
 *  thread moves between groups as it is re-filed, so `listed` reads the WHOLE
 *  list: the archived count moves only when a listed thread leaves the list,
 *  or a working one joins it. */
function noteBlock(block: ConversationTurnBlock): void {
  const keep = !!block.archived === session.listArchived;
  const listed = groupsRef.value?.querySelector(`[data-turn-id="${block.turn_id}"]`) != null;
  if (keep ? !listed && block.working : listed) void session.refreshArchivedCount();
}

/** Registered with the session store (D17) — the store keeps `historyLoading`
 *  and the AuthError handling; each group owns its own pages. One group per
 *  project is mounted here and loading its first page, and the loop covers a
 *  tab change mid-load, as before. */
async function _loadRecent(): Promise<void> {
  let archived: boolean;
  do {
    archived = session.listArchived;
    await projects.load();
    await nextTick(); // let a group per project mount
    await Promise.all(groupRefs.value.map((group) => group.ready()));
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

// Whether the reader is at the bottom: followed when a thread appears there.
let _stuck = true;

function _onScroll(): void {
  // While a thread is open the list is hidden, so the scroll position says
  // nothing about where the reader is on it.
  if (!session.threadOpen) _stuck = _atBottom();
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
  },
);

// A tab switch remounts every group (its key names the tab) onto the other
// tab's first page.
watch(
  () => session.listArchived,
  async () => {
    hasRows.value = false;
    _stuck = true;
    void session.refreshArchivedCount();
    await session.loadRecentConversation();
    await nextTick();
    _scrollToBottom();
  },
);

// turnDom dispatches 'turn-upserted' after every render (load, live refetch):
// track whether the list has any row.
function onTurnUpserted(): void {
  const c = groupsRef.value;
  if (!c) return;
  hasRows.value = c.querySelector('[data-turn-id]') !== null;
  // A new thread, or one that just gained a message, moves to the bottom: keep
  // it in view for a reader already there.
  if (_stuck && !session.threadOpen) _scrollToBottom();
}

onMounted(async () => {
  document.addEventListener('turn-upserted', onTurnUpserted);

  session.registerHistoryLoader(_loadRecent);
  void session.refreshArchivedCount();
  await session.loadRecentConversation();
  loaded.value = true;

  await nextTick();
  _scrollToBottom();
  _stuck = true;

  window.addEventListener('scroll', _onScroll, { passive: true });
});

onBeforeUnmount(() => {
  window.removeEventListener('scroll', _onScroll);
  document.removeEventListener('turn-upserted', onTurnUpserted);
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

    <div ref="groupsRef" class="thread-list__groups">
      <ThreadGroup
        v-for="group in groups"
        :key="`${session.listArchived}:${group.key}`"
        ref="groupRefs"
        :project-id="group.projectId"
        :archived="session.listArchived"
        :title="group.title"
        :colour="group.colour"
        @block="noteBlock"
      />
    </div>

    <p v-if="loaded && !hasRows && !session.historyLoading" class="thread-list__empty">
      {{ session.listArchived ? 'Nothing archived.' : 'No threads yet. Say something below to start one.' }}
    </p>

    <LoadingSkeleton v-if="session.historyLoading" class="history-loader" :rows="6" label="Loading threads" />
  </main>
</template>

<style scoped lang="scss">
.thread-list__head,
.thread-list__groups,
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

.thread-list__groups {
  display: flex;
  flex-direction: column;
  gap: var(--space-md);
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
