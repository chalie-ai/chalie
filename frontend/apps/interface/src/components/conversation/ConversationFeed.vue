<!-- The thread list groups every thread under its project — Uncategorised first,
     then each project A–Z — each group folding under its header and paging
     itself (ThreadGroup.vue). The page opens scrolled to the bottom; its tabs
     show the active threads or the archived ones, never both. It holds no
     thread data itself.

     It is also the thread sidebar: while a thread is open the SAME list — the
     same one instance, with its groups, its pages, its fold keys and its rows —
     sits docked at the left of the thread panel, or slides in from the left
     below the breakpoint (stores/threadSidebar.vue says which, App.vue shows
     it). As a sidebar it scrolls itself instead of the page, and its heading is
     the way home: closing the open thread leaves the list as the whole page. -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { LoadingSkeleton } from '@chalie/shared';
import type { ConversationTurnBlock } from '../../api/conversation';
import { useSessionStore } from '../../stores/session';
import { useProjectsStore } from '../../stores/projects';
import { useThreadSidebarStore } from '../../stores/threadSidebar';
import ThreadGroup from './ThreadGroup.vue';

const session = useSessionStore();
const projects = useProjectsStore();
const sidebar = useThreadSidebarStore();

// Uncategorised first, then one group per project — `list` is already sorted A–Z.
const groups = computed(() => [
  { key: 'none', projectId: null, title: 'Uncategorised', colour: null },
  ...projects.list.map((p) => ({ key: String(p.id), projectId: p.id, title: p.name, colour: p.colour })),
]);

/** The list's own root: the page while it is the page, the scroller of the
 *  sidebar while a thread is open beside it. */
const feedRef = ref<HTMLElement | null>(null);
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

// The list reads bottom-up, so it opens at its bottom and a row that belongs
// there is kept in view. Where "bottom" is depends on where the list is: the
// page itself while the list IS the page, its own element once it is a sidebar
// of a fixed height beside an open thread.
function _scrollToBottom(): void {
  const el = feedRef.value;
  if (sidebar.showing && el) {
    el.scrollTop = el.scrollHeight;
    return;
  }
  window.scrollTo({ top: document.documentElement.scrollHeight, behavior: 'instant' });
}

// The bottom of the list is in view: within 150px of it.
function _atBottom(): boolean {
  const el = feedRef.value;
  if (sidebar.showing && el) return el.scrollTop + el.clientHeight >= el.scrollHeight - 150;
  return window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 150;
}

// Put the list's place into whichever scroller it is in now.
function _setScrollTop(top: number): void {
  const el = feedRef.value;
  if (sidebar.showing && el) el.scrollTop = top;
  else window.scrollTo(0, top);
}

// Whether the reader is at the bottom: followed when a thread appears there.
let _stuck = true;

function _onScroll(): void {
  // Only a list that is on the page has a reader on it: hidden (an open thread
  // with the sidebar collapsed) its scroll position says nothing.
  if (sidebar.visible) _stuck = _atBottom();
}

// Showing or hiding the list, and the sidebar moving it from the page into a
// column of its own, all reset its scroll position. Keep the reader's place
// through every one of those: read it off the scroller the list is LEAVING, and
// put it back on the one it is arriving in.
let _listScrollTop = 0;
watch(
  () => [sidebar.visible, sidebar.showing] as const,
  async ([visible], [wasVisible, wasShowing]) => {
    if (wasVisible) _listScrollTop = wasShowing ? feedRef.value?.scrollTop ?? 0 : window.scrollY;
    if (!visible) return;
    await nextTick();
    _setScrollTop(_listScrollTop);
    _stuck = _atBottom();
  },
);

// Choosing a row in the overlay: the thread opens and the overlay steps aside,
// so what was chosen is what is looked at.
watch(
  () => [session.panelThreadId, session.panelType] as const,
  () => {
    if (sidebar.overlay) sidebar.closeOverlay();
  },
);

/** The sidebar's heading: close the open thread. The list it was beside becomes
 *  the whole page again — which is where a new thread is started. */
function goHome(): void {
  sidebar.closeOverlay();
  session.closeThreadPanel();
}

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
  // it in view for a reader already there — on the page, or in the sidebar.
  if (_stuck && sidebar.visible) _scrollToBottom();
}

// In the overlay the list takes the focus when it opens (the store moves it
// here), so the keyboard starts inside it rather than behind the scrim.
watch(feedRef, (el) => {
  sidebar.listRef = el;
});

onMounted(async () => {
  document.addEventListener('turn-upserted', onTurnUpserted);
  // As a sidebar the list scrolls itself, so its own scroll is what says where
  // the reader is; as the page it is the window that scrolls.
  feedRef.value?.addEventListener('scroll', _onScroll, { passive: true });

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
  feedRef.value?.removeEventListener('scroll', _onScroll);
  document.removeEventListener('turn-upserted', onTurnUpserted);
  if (sidebar.listRef === feedRef.value) sidebar.listRef = null;
});
</script>

<template>
  <main
    id="conversationFeed"
    ref="feedRef"
    class="conversation-spine thread-list"
    :class="{ 'thread-list--docked': sidebar.docked, 'thread-list--overlay': sidebar.overlay }"
    tabindex="-1"
  >
    <div class="thread-list__head">
      <!-- The heading stays the heading. As a sidebar it is also a control: it
           closes the open thread and leaves the full list, which is where a new
           thread is started. -->
      <h2 class="thread-list__title">
        <button
          v-if="sidebar.showing"
          type="button"
          class="thread-list__home"
          title="Close this thread and show all threads"
          @click="goHome"
        >
          Threads
        </button>
        <template v-else>Threads</template>
      </h2>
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

// In the narrow sidebar the Active/Archived switch drops under the heading
// rather than running into it.
.thread-list__head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin-bottom: var(--space-md);
}

.thread-list__title {
  margin: 0;
  font: 600 20px/1.2 var(--font-ui);
}

// The heading as the way home — the heading's own type, since it stands inside
// it, and the underline is what says it is a control.
.thread-list__home {
  padding: 0;
  background: none;
  color: inherit;
  font: inherit;
  cursor: pointer;
}

.thread-list__home:hover {
  text-decoration: underline;
}

.thread-list__tabs {
  display: inline-flex;
  gap: 2px;

  button {
    height: 28px;
    padding: 0 10px;
    font: 500 var(--fs-mono) / 1 var(--font-ui);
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
