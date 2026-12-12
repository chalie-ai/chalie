<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { computed, nextTick, onBeforeUnmount, onMounted, provide, ref, watch } from 'vue';
import { LoadingSkeleton } from '@chalie/shared';
import { ConfigType } from '@chalie/shared';
import type { DelegateRef } from '@chalie/shared';
import type { ThreadBlock, DelegateThreadBlock, PlanTask } from '../../api/conversation';
import { NEW_THREAD_ID, useSessionStore } from '../../stores/session';
import { usePendingStore } from '../../stores/pending';
import { useCompactionStore } from '../../stores/compaction';
import { useProjectsStore } from '../../stores/projects';
import { useAgentsStore } from '../../stores/agents';
import { useTurnsStore } from '../../stores/turns';
import { delegateState } from '../../utils/liveActTrail';
import { conversation as convoApi } from '../../api/conversation';
import {
  registerSurface,
  unregisterSurface,
  clearSurfaceContainer,
  mountedBlock,
  nextTicket,
  prependOlderTurns,
  upsertDelegateTurn,
  upsertTurnToSurfaces,
} from '../../utils/turnDom';
import { delegateName, subagentKind } from '../../utils/delegateChannel';
import { quotePreview } from '../../utils/quoteBlocks';
import { livePlan } from '../../utils/plan';
import ThreadView from './ThreadView.vue';
import { useScrollAnchor } from '../../composables/useScrollAnchor';
import PendingMessages from './PendingMessages.vue';
import ThreadMenu from './ThreadMenu.vue';
import ProjectThreadsMenu from './ProjectThreadsMenu.vue';
import PlanPill from './PlanPill.vue';
import InputDock from '../layout/InputDock.vue';
import { HAS_DOCK } from '../../utils/hasDock';
import { useThreadSidebarStore } from '../../stores/threadSidebar';
import DockError from '../layout/DockError.vue';

const THREAD_SURFACE_ID = 'thread-panel';
const DELEGATE_SURFACE_ID = 'delegate-pop-out';

const props = withDefaults(defineProps<{ mode?: 'thread' | 'delegate' }>(), { mode: 'thread' });

const delegateMode = props.mode === 'delegate';

const surfaceId = delegateMode ? DELEGATE_SURFACE_ID : THREAD_SURFACE_ID;

const session = useSessionStore();
const projects = useProjectsStore();
const agents = useAgentsStore();
const sidebar = useThreadSidebarStore();
const compaction = useCompactionStore();
const turns = useTurnsStore();

const open = computed(() => (delegateMode ? session.panelDelegate != null : session.threadOpen));

const pendingLane = computed(() =>
  delegateMode || session.panelThreadId == null
    ? null
    : { type: session.panelType, threadId: session.panelThreadId },
);

const heading = ref('Thread');
const archived = ref(false);

provide(HAS_DOCK, computed(() => !delegateMode && session.panelThreadId != null && !archived.value));
const projectId = ref<number | null>(null);
const newThread = computed(() => !delegateMode && session.panelThreadId === NEW_THREAD_ID);
const project = computed(() => projects.byId(newThread.value ? session.newThreadProject : projectId.value));
const hydrated = ref(false);
const expired = ref(false);
const blockWorking = ref(false);
const blockModel = ref<string | null>(null);
const lastTurnId = ref<number | null>(null);
const renaming = ref(false);
const draftName = ref('');
const nameRef = ref<HTMLInputElement | null>(null);
let saving = false;

const bodyRef = ref<HTMLElement | null>(null);
const turnsRef = ref<HTMLElement | null>(null);
useScrollAnchor(bodyRef, turnsRef, '.turn-view', () => onBodyScroll());
const TOP_SLACK_PX = 64;
let openSeq = 0;
let pagerArmed = false;
let loadingOlder = false;
let hasOlder = false;
let oldestId: number | null = null;
const backRef = ref<HTMLButtonElement | null>(null);
const toggleRef = ref<HTMLButtonElement | null>(null);
let opener: HTMLElement | null = null;

function focusLeadControl(): void {
  const lead = delegateMode ? backRef.value : toggleRef.value;
  lead?.focus();
}

function close(): void {
  session.dismissRenameError();
  session.showList(archived.value);
  session.closeThreadPanel();
}

const sidebarShowing = computed(() => sidebar.showing);

function toggleSidebar(): void {
  sidebar.toggle();
  if (!sidebar.showing) toggleRef.value?.focus();
}

const agent = computed(() =>
  delegateMode
    ? (agents.active.find((row) => row.channel === session.panelDelegate?.channel) ?? null)
    : null,
);

const subagentModel = computed(() => agent.value?.model ?? blockModel.value);

const parent = computed<{ thread_id: number; type: string } | null>(() => {
  if (!delegateMode) return null;
  const row = agent.value;
  if (row != null) {
    return {
      thread_id: row.spawned_in_thread,
      type: row.spawned_by_channel === 'schedule' ? ConfigType.SCHEDULED : ConfigType.USER,
    };
  }
  return session.panelThreadId == null
    ? null
    : { thread_id: session.panelThreadId, type: session.panelType };
});

const PARENT_CHIP_CHARS = 12;

const fetchedParentTitle = ref('');

const parentKey = computed(() => {
  const p = parent.value;
  return p == null ? '' : `${p.type}:${p.thread_id}`;
});

const parentTitle = computed(() => {
  const p = parent.value;
  if (p == null) return '';
  if (p.thread_id === session.panelThreadId && p.type === session.panelType) {
    return session.panelTitle.trim() || 'Thread';
  }
  return fetchedParentTitle.value.trim() || 'Thread';
});

const parentChipTitle = computed(() => {
  const title = parentTitle.value;
  return title.length > PARENT_CHIP_CHARS
    ? `${title.slice(0, PARENT_CHIP_CHARS)}…`
    : title;
});

watch(
  parentKey,
  async (key) => {
    fetchedParentTitle.value = '';
    const p = parent.value;
    if (p == null) return;
    if (p.thread_id === session.panelThreadId && p.type === session.panelType) return;
    try {
      const block = await convoApi.thread(p.thread_id, p.type);
      if (parentKey.value !== key) return;
      fetchedParentTitle.value = block.gist || quotePreview(block.preview) || '';
    } catch (err) {
      console.warn('[ThreadPanel] parent thread title failed to load', p.thread_id, p.type, err);
    }
  },
  { immediate: true },
);

const running = computed(() => {
  const target = session.panelDelegate;
  if (target == null) return false;
  return delegateState({ ...target, working: blockWorking.value }) === 'working';
});

const plan = computed<PlanTask[]>(() =>
  blockWorking.value && lastTurnId.value != null
    ? livePlan(turns.byId[lastTurnId.value]?.messages ?? [])
    : [],
);

function openParentThread(): void {
  const p = parent.value;
  if (p == null) return;
  session.closeDelegatePanel();
  session.openThreadPanel(p.thread_id, p.type);
}

function backToSubagents(): void {
  if (agents.active.length > 0) agents.open();
  session.closeDelegatePanel();
}

async function stopSubagent(): Promise<void> {
  const target = session.panelDelegate;
  if (target == null) return;
  await session.requestStop(target);
}

function trackBlock(block: ThreadBlock | DelegateThreadBlock): void {
  blockWorking.value = block.working;
  lastTurnId.value = block.turns.at(-1) ?? null;
  if (delegateMode) blockModel.value = block.model ?? null;
}

function applyBlock(block: ThreadBlock): void {
  trackBlock(block);
  heading.value = block.gist || quotePreview(block.preview) || 'Thread';
  archived.value = !!block.archived;
  projectId.value = block.project_id ?? null;
  session.panelTitle = heading.value;
}

function startRename(): void {
  if (archived.value) return;
  draftName.value = heading.value;
  renaming.value = true;
  void nextTick(() => {
    nameRef.value?.focus();
    nameRef.value?.select();
  });
}

function cancelRename(): void {
  renaming.value = false;
  session.dismissRenameError();
}

async function saveRename(): Promise<void> {
  const turnId = session.panelThreadId;
  if (!renaming.value || saving) return;
  const name = draftName.value.trim();
  if (!name || name === heading.value || turnId == null) {
    renaming.value = false;
    return;
  }
  saving = true;
  try {
    if (await session.renameThread(turnId, session.panelType, name)) renaming.value = false;
  } finally {
    saving = false;
  }
}

function _teardownSurface(): void {
  openSeq++;
  pagerArmed = false;
  loadingOlder = false;
  hasOlder = false;
  oldestId = null;
  unregisterSurface(surfaceId);
  if (turnsRef.value) clearSurfaceContainer(turnsRef.value);
  renaming.value = false;
  heading.value = 'Thread';
  archived.value = false;
  projectId.value = null;
  hydrated.value = false;
  expired.value = false;
  blockWorking.value = false;
  lastTurnId.value = null;
  if (!delegateMode) {
    session.panelTitle = '';
    compaction.forgetNotes();
  }
}

async function _openTurn(turnId: number, type: string): Promise<void> {
  _teardownSurface();
  await nextTick();
  if (!turnsRef.value || session.panelThreadId !== turnId || session.panelType !== type) return;
  focusLeadControl();

  registerSurface({
    id: surfaceId,
    type,
    container: turnsRef.value,
    component: ThreadView,
    accepts: (id) => id === turnId,
  });

  if (turnId === NEW_THREAD_ID) {
    heading.value = 'New thread';
    hydrated.value = true;
    return;
  }

  session.threadExpanding = true;
  const ticket = nextTicket();
  try {
    const block = await convoApi.thread(turnId, type);
    if (session.panelThreadId !== turnId || session.panelType !== type) return;
    if (block.type !== type) {
      console.warn(
        '[ThreadPanel] refetched turn', turnId, 'came back as type', block.type,
        'but was requested as', type, '— trusting the fetched type',
      );
    }
    applyBlock(block);
    upsertTurnToSurfaces(block, block.type, { ticket });
    hydrated.value = true;
  } catch {
    if (session.panelThreadId !== turnId || session.panelType !== type) return;
    hydrated.value = true;
    session.errorMessage = 'Failed to load this thread';
  } finally {
    if (session.panelThreadId === turnId && session.panelType === type) {
      session.threadExpanding = false;
    }
  }
}

function isOpenDelegate(target: DelegateRef): boolean {
  const current = session.panelDelegate;
  return current != null && current.channel === target.channel && current.thread_id === target.thread_id;
}

async function _openDelegate(target: DelegateRef): Promise<void> {
  _teardownSurface();
  heading.value = session.panelDelegateTitle.trim() || subagentKind(delegateName(target.channel)).name;
  await nextTick();
  if (!turnsRef.value || !isOpenDelegate(target)) return;
  focusLeadControl();

  registerSurface({
    id: surfaceId,
    channel: target.channel,
    container: turnsRef.value,
    component: ThreadView,
    accepts: (id) => id === target.thread_id,
  });

  const ticket = nextTicket();
  try {
    const block = await convoApi.delegateThread(target.thread_id, target.channel);
    if (!isOpenDelegate(target)) return;
    hydrated.value = true;
    trackBlock(block);
    expired.value = block.turns.length === 0;
    if (!expired.value) upsertDelegateTurn(block, { ticket });
  } catch (err) {
    if (!isOpenDelegate(target)) return;
    console.warn('[ThreadPanel] delegate turn', target.thread_id, 'on', target.channel, 'failed to load', err);
    hydrated.value = true;
    session.errorMessage = 'Failed to load this transcript';
  }
}

watch(open, (isOpen) => {
  if (isOpen) {
    opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    return;
  }
  if (opener?.isConnected) opener.focus();
  opener = null;
});

if (delegateMode) {
  watch(
    () => session.panelDelegate,
    (delegate) => {
      if (delegate == null) {
        _teardownSurface();
        return;
      }
      void _openDelegate(delegate);
    },
  );
} else {
  watch(
    () => [session.panelThreadId, session.panelType] as const,
    ([turnId, type]) => {
      if (turnId == null) {
        _teardownSurface();
        return;
      }
      void _openTurn(turnId, type);
    },
  );

  watch(() => session.renameTick, () => startRename());
}

function isPanelTurn(detail: { turnId: number; type?: string; channel?: string }): boolean {
  if (delegateMode) {
    const target = session.panelDelegate;
    return target != null && detail.channel === target.channel && detail.turnId === target.thread_id;
  }
  return detail.turnId === session.panelThreadId && detail.type === session.panelType;
}

function isDelegateBlock(block: ThreadBlock | DelegateThreadBlock): block is DelegateThreadBlock {
  return block.type === null;
}

function onTurnUpserted(e: Event): void {
  if (!open.value) return;
  const detail = (
    e as CustomEvent<{
      turnId: number;
      type?: string;
      channel?: string;
      block?: ThreadBlock | DelegateThreadBlock;
    }>
  ).detail;
  if (!isPanelTurn(detail)) return;
  trackLoaded();
  if (delegateMode) {
    if (detail.block) trackBlock(detail.block);
  } else if (detail.block && !isDelegateBlock(detail.block)) {
    applyBlock(detail.block);
  }
  expired.value = false;
  nextTick(() => {
    const el = bodyRef.value;
    if (!el) return;
    el.scrollTop = el.scrollHeight;
    pagerArmed = true;
    if (atTop(el)) void loadOlder();
  });
}

function trackLoaded(): void {
  const block = turnsRef.value ? mountedBlock(turnsRef.value) : null;
  hasOlder = block?.has_more ?? false;
  oldestId = block?.turns[0] ?? null;
}

function atTop(el: HTMLElement): boolean {
  return el.scrollTop <= TOP_SLACK_PX;
}

function onBodyScroll(): void {
  const el = bodyRef.value;
  if (pagerArmed && el && atTop(el)) void loadOlder();
}

function fetchOlder(before: number): Promise<ThreadBlock | DelegateThreadBlock> | null {
  if (delegateMode) {
    const target = session.panelDelegate;
    return target ? convoApi.delegateThread(target.thread_id, target.channel, before) : null;
  }
  const turnId = session.panelThreadId;
  return turnId == null ? null : convoApi.thread(turnId, session.panelType, before);
}

async function loadOlder(): Promise<void> {
  const el = bodyRef.value;
  const container = turnsRef.value;
  if (loadingOlder || !hasOlder || oldestId == null || !el || !container) return;
  if (container.querySelector('.loading-skeleton')) return;
  const request = fetchOlder(oldestId);
  if (!request) return;
  const seq = openSeq;
  loadingOlder = true;
  try {
    const page = await request;
    if (seq !== openSeq) return;
    prependOlderTurns(page, container);
    trackLoaded();
  } catch (err) {
    if (seq !== openSeq) return;
    console.warn('[ThreadPanel] older messages failed to load', err);
    pagerArmed = false;
    session.errorMessage = 'Failed to load older messages';
    return;
  } finally {
    if (seq === openSeq) loadingOlder = false;
  }
  if (atTop(el)) void loadOlder();
}

const pending = usePendingStore();
watch(
  () => (pendingLane.value ? pending.laneFor(pendingLane.value.type, pendingLane.value.threadId).length : 0),
  () => {
    nextTick(() => {
      const el = bodyRef.value;
      if (el) el.scrollTop = el.scrollHeight;
    });
  },
);

function onKeydown(e: KeyboardEvent): void {
  if (e.key !== 'Escape' || !open.value) return;
  if (!delegateMode && session.panelDelegate != null) return;
  if (delegateMode) {
    session.closeDelegatePanel();
    return;
  }
  if (sidebar.overlay) {
    sidebar.closeOverlay();
    return;
  }
  close();
}

onMounted(() => {
  if (!delegateMode) void projects.load();
  document.addEventListener('keydown', onKeydown);
  document.addEventListener('turn-upserted', onTurnUpserted);
  if (delegateMode) {
    if (session.panelDelegate != null) void _openDelegate(session.panelDelegate);
  } else if (session.panelThreadId != null) {
    void _openTurn(session.panelThreadId, session.panelType);
  }
});

watch(toggleRef, (el) => {
  sidebar.toggleRef = el;
});

onBeforeUnmount(() => {
  document.removeEventListener('keydown', onKeydown);
  document.removeEventListener('turn-upserted', onTurnUpserted);
  if (sidebar.toggleRef === toggleRef.value) sidebar.toggleRef = null;
  _teardownSurface();
});
</script>

<template>
  <section
    v-if="open"
    class="thread-panel"
    :class="{
      'thread-panel--delegate': delegateMode,
      'thread-panel--docked': !delegateMode && sidebar.docked,
    }"
    :aria-label="delegateMode ? `${heading} subagent transcript` : heading"
    :data-dock-scope="delegateMode ? undefined : session.panelThreadId"
  >
    <header class="thread-panel__header">
      <template v-if="!delegateMode">
        <button
          ref="toggleRef"
          class="thread-panel__back thread-panel__toggle"
          type="button"
          aria-label="Threads sidebar"
          title="Threads"
          aria-controls="conversationFeed"
          :aria-expanded="sidebarShowing"
          @click="toggleSidebar"
        >
          <Icon name="panel-left" :size="16" />
        </button>
        <PlanPill v-if="plan.length" :tasks="plan" />
        <ProjectThreadsMenu v-if="project" :project="project" />
        <input
          v-if="renaming"
          ref="nameRef"
          v-model="draftName"
          class="thread-panel__title thread-panel__name"
          aria-label="Thread name"
          @keydown.enter.prevent="saveRename"
          @keydown.escape.stop="cancelRename"
          @blur="saveRename"
        />
        <span v-else class="thread-panel__title">{{ heading }}</span>
        <ThreadMenu
          v-if="session.panelThreadId != null && !newThread && hydrated"
          :turn-id="session.panelThreadId"
          :type="session.panelType"
          :archived="archived"
          :project-id="projectId"
          :title="heading"
          @rename="startRename"
        />
      </template>

      <template v-else>
        <button
          ref="backRef"
          class="thread-panel__back"
          type="button"
          aria-label="Back to subagents"
          title="Back to subagents"
          @click="backToSubagents"
        >
          <Icon name="arrow-left" :size="16" />
        </button>
        <button
          v-if="parent"
          class="thread-panel__parent"
          type="button"
          :title="parentTitle"
          :aria-label="`Open thread: ${parentTitle}`"
          @click="openParentThread"
        >
          {{ parentChipTitle }}
        </button>
        <PlanPill v-if="plan.length" class="thread-panel__plan" :tasks="plan" />
        <button
          v-if="running"
          class="thread-panel__stop"
          type="button"
          aria-label="Stop subagent"
          title="Stop subagent"
          @click="stopSubagent"
        >
          <span class="thread-panel__stop-glyph" aria-hidden="true" />
        </button>
        <span class="thread-panel__title">{{ heading }}</span>
      </template>
    </header>

    <div
      ref="bodyRef"
      class="thread-panel__body"
      :data-quote-dock="!delegateMode && session.panelThreadId != null ? 'thread_view_dock' : undefined"
      @scroll.passive="onBodyScroll"
    >
      <LoadingSkeleton v-if="!hydrated" class="thread-panel__loader" :rows="6" label="Loading thread" />
      <div v-else-if="expired" class="thread-panel__expired">
        <p class="thread-panel__expired-title">Transcript expired</p>
        <p class="thread-panel__expired-note">This subagent's transcript is no longer kept.</p>
      </div>
      <div ref="turnsRef" class="thread-panel__turns" />

      <PendingMessages v-if="pendingLane" :type="pendingLane.type" :thread-id="pendingLane.threadId" />
    </div>

    <DockError
      v-if="delegateMode || session.panelThreadId == null || archived"
      class="thread-panel__error"
    />

    <InputDock
      v-if="!delegateMode && session.panelThreadId != null && !archived"
      :key="`${session.panelType}:${session.panelThreadId}`"
      dock-id="thread_view_dock"
      :turn-id="session.panelThreadId"
      :type="session.panelType"
    />
    <p v-else-if="archived" class="thread-panel__archived">Archived. Restore it to reply.</p>
    <p v-if="delegateMode && subagentModel" class="thread-panel__model">{{ subagentModel }}</p>
  </section>
</template>

<style scoped lang="scss">
.thread-panel {
  position: fixed;
  inset: var(--presence-bar-h) 0 0;
  z-index: 120;
  display: flex;
  flex-direction: column;
  background: var(--surface);
  overflow: hidden;
}

.thread-panel--docked {
  left: var(--thread-sidebar-width);
}

.thread-panel--delegate {
  inset: var(--presence-bar-h) 0 0 auto;
  width: min(760px, 95%);
  border-left: 1px solid var(--line);
  z-index: 140;
}

@media (max-width: 640px) {
  .thread-panel--delegate {
    width: 100%;
  }
}

.thread-panel__header {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  gap: 11px;
  height: 46px;
  padding: 0 26px;
}

.thread-panel__back {
  display: flex;
  align-items: center;
  gap: 7px;
  margin-left: -4px;
  padding: 5px 9px 5px 6px;
  background: none;
  color: var(--muted);
  font:
    500 var(--fs-body) var(--font-ui);
  cursor: pointer;
}

.thread-panel__toggle {
  padding: 6px;
}

.thread-panel__back:hover {
  color: var(--text);
  background: var(--surface-2);
}

.thread-panel__back:active {
  translate: 0 1px;
}

.thread-panel--delegate .thread-panel__header {
  display: grid;
  grid-template-columns: auto auto auto minmax(0, 1fr);
  grid-template-areas:
    'back chip pill stop'
    'title title title title';
  align-items: center;
  gap: 2px var(--read-gap-sm, 10px);
  height: auto;
  padding: var(--read-gap-sm, 10px) var(--space-md);
}

.thread-panel--delegate .thread-panel__back {
  grid-area: back;
  justify-self: start;
  min-width: 0;
  margin-left: -6px;
  padding: 6px;
}

.thread-panel--delegate .thread-panel__parent {
  grid-area: chip;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  padding: 2px var(--space-sm);
  border: 0;
  border-radius: var(--radius);
  background: none;
  color: var(--muted);
  font:
    500 var(--fs-mono) var(--font-ui);
  cursor: pointer;
}

.thread-panel--delegate .thread-panel__parent:hover {
  color: var(--text);
  background: var(--surface-2);
}

.thread-panel--delegate .thread-panel__parent:active {
  translate: 0 1px;
}

.thread-panel--delegate .thread-panel__plan {
  grid-area: pill;
  min-width: 0;
}

.thread-panel--delegate .thread-panel__stop {
  grid-area: stop;
  justify-self: end;
}

.thread-panel--delegate .thread-panel__title {
  grid-area: title;
  min-width: 0;
}

.thread-panel__stop {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 6px;
  background: none;
  border: 0;
  border-radius: var(--radius);
  color: var(--muted);
  cursor: pointer;
}

.thread-panel__stop-glyph {
  inline-size: 10px;
  block-size: 10px;
  border-radius: 2px;
  background: currentColor;
  flex-shrink: 0;
}

.thread-panel__stop:hover {
  color: var(--text);
  background: var(--surface-2);
}

.thread-panel__stop:active {
  translate: 0 1px;
}

.thread-panel__title {
  font:
    600 var(--fs-title) var(--font-ui);
  letter-spacing: -0.01em;
  color: var(--text);
  flex: 1;
  min-width: 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.thread-panel__name {
  height: var(--control-h);
  margin-left: -12px;
}

.thread-panel__body {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overflow-anchor: none;
  padding: 32px 0 var(--space-lg);
  mask-image: linear-gradient(to bottom, transparent, #000 32px, #000 calc(100% - 24px), transparent);
}

.thread-panel__error {
  flex-shrink: 0;
  max-width: none;
  margin: 0 var(--space-lg) var(--space-md);
}

.thread-panel__archived {
  margin: 0;
  padding: 12px 26px;
  flex-shrink: 0;
  color: var(--muted);
  font:
    400 var(--fs-body) var(--font-ui);
}

.thread-panel__model {
  margin: 0;
  padding: 6px 26px 10px;
  flex-shrink: 0;
  color: var(--muted);
  font:
    400 var(--fs-mono) var(--font-ui);
}

.thread-panel__loader {
  padding: 32px 26px;
}

.thread-panel__expired {
  padding: 32px 26px;
  text-align: center;
}

.thread-panel__expired-title {
  margin: 0 0 6px;
  font-weight: 600;
  color: var(--text);
}

.thread-panel__expired-note {
  margin: 0;
  font-size: var(--fs-body);
  color: var(--muted);
}
</style>
