<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { Icon, LoadingSkeleton } from '@chalie/shared';
import type { ThreadBlock } from '../../api/conversation';
import { useSessionStore } from '../../stores/session';
import { useProjectsStore } from '../../stores/projects';
import { useThreadSidebarStore } from '../../stores/threadSidebar';
import ThreadGroup from './ThreadGroup.vue';

const session = useSessionStore();
const projects = useProjectsStore();
const sidebar = useThreadSidebarStore();

const groups = computed(() => [
  { key: 'none', projectId: null, title: 'Uncategorised', colour: null },
  ...projects.list.map((p) => ({ key: String(p.id), projectId: p.id, title: p.name, colour: p.colour })),
]);

const feedRef = ref<HTMLElement | null>(null);
const groupsRef = ref<HTMLElement | null>(null);
const groupRefs = ref<InstanceType<typeof ThreadGroup>[]>([]);
const hasRows = ref(false);
const loaded = ref(false);

function noteBlock(block: ThreadBlock): void {
  const keep = !!block.archived === session.listArchived;
  const listed = groupsRef.value?.querySelector(`[data-thread-id="${block.thread_id}"]`) != null;
  if (keep ? !listed && block.working : listed) void session.refreshArchivedCount();
}

async function _loadRecent(): Promise<void> {
  let archived: boolean;
  do {
    archived = session.listArchived;
    await projects.load();
    await nextTick();
    await Promise.all(groupRefs.value.map((group) => group.ready()));
  } while (archived !== session.listArchived);
}

function _scrollToBottom(): void {
  const el = feedRef.value;
  if (sidebar.showing && el) {
    el.scrollTop = el.scrollHeight;
    return;
  }
  const page = document.documentElement;
  window.scrollTo({ top: page.scrollHeight - page.clientHeight, behavior: 'instant' });
}

function _atBottom(): boolean {
  const el = feedRef.value;
  if (sidebar.showing && el) return el.scrollTop + el.clientHeight >= el.scrollHeight - 150;
  return window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 150;
}

function _setScrollTop(top: number): void {
  const el = feedRef.value;
  if (sidebar.showing && el) el.scrollTop = top;
  else window.scrollTo(0, top);
}

let _stuck = true;

function _onScroll(): void {
  if (sidebar.visible) _stuck = _atBottom();
}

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

watch(
  () => [session.panelThreadId, session.panelType, session.newThreadProject] as const,
  () => {
    if (sidebar.overlay) sidebar.closeOverlay();
  },
);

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

watch(
  () => session.reconnectTick,
  async () => {
    await projects.load();
    await nextTick();
    await Promise.all(groupRefs.value.map((group) => group.refresh()));
  },
);

function onTurnUpserted(): void {
  const c = groupsRef.value;
  if (!c) return;
  hasRows.value = c.querySelector('[data-thread-id]') !== null;
  if (_stuck && sidebar.visible) _scrollToBottom();
}

watch(feedRef, (el) => {
  sidebar.listRef = el;
});

onMounted(async () => {
  document.addEventListener('turn-upserted', onTurnUpserted);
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
      <button v-if="sidebar.showing" type="button" class="btn btn-primary thread-list__new" @click="session.openNewThread(null)">
        <Icon name="plus" :size="16" />New thread
      </button>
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
  flex-direction: column;
  align-items: flex-start;
  margin-bottom: var(--space-md);
}

.thread-list__new {
  margin-bottom: var(--space-lg);
  font-size: var(--fs-mono);
}

.thread-list__tabs {
  display: inline-flex;
  gap: 2px;

  button {
    height: 14px;
    padding: 0 6px;
    font: 500 8pt / 1 var(--font-ui);
    background: transparent;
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
