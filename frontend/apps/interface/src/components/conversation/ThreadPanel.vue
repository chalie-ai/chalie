<!-- The open thread: one thread in full, in place of the thread list, with a
     back control to the list — or a watch-only view of one delegate
     (subagent) turn's transcript (no reply, only a stop while it runs).
     Registers its body as a DOM-contract surface (D14) and fetches its own
     turn via REST — no buffer read for rendering. -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, provide, ref, watch } from 'vue';
import { LoadingSkeleton } from '@chalie/shared';
import { ArrowLeft } from '@lucide/vue';
import type { DelegateRef } from '@chalie/shared';
import type { ConversationTurnBlock } from '../../api/conversation';
import { useSessionStore } from '../../stores/session';
import { usePendingStore } from '../../stores/pending';
import { useProjectsStore } from '../../stores/projects';
import { conversation as convoApi } from '../../api/conversation';
import {
  registerSurface,
  unregisterSurface,
  clearSurfaceContainer,
  nextTicket,
  upsertDelegateTurn,
  upsertTurnToSurfaces,
} from '../../utils/turnDom';
import { delegateName, subagentKind } from '../../utils/delegateChannel';
import { quotePreview } from '../../utils/quoteBlocks';
import { preloadRichCards } from '../rich/richRegistry';
import TurnView from './TurnView.vue';
import PendingMessages from './PendingMessages.vue';
import ThreadMenu from './ThreadMenu.vue';
import InputDock from '../layout/InputDock.vue';
import { HAS_DOCK } from '../../utils/hasDock';
import DockError from '../layout/DockError.vue';

const PANEL_SURFACE_ID = 'thread-panel';

const session = useSessionStore();
const projects = useProjectsStore();

const delegateMode = computed(() => session.panelDelegate != null);
const open = computed(() => session.threadOpen);

/** The open thread's lane, or none: the rows waiting at the thread's bottom
 *  are the person's own replies into it. A delegate transcript is not a
 *  typed thread — it has no lane of its own (and no dock to reply from). */
const pendingLane = computed(() =>
  session.panelThreadId == null
    ? null
    : { type: session.panelType, threadId: session.panelThreadId },
);

const heading = ref('Thread');
/** Whether the open thread is archived: its head offers Restore then, and
 *  back returns to the Archived tab. */
const archived = ref(false);

// Replies here offer a speaker button only while this panel has an input dock
// (the TTS player lives in one): not for an archived thread or a transcript.
provide(HAS_DOCK, computed(() => session.panelThreadId != null && !archived.value));
/** The project the open thread is filed under; null is Uncategorised. */
const projectId = ref<number | null>(null);
/** Its label, once the projects list has resolved the id. */
const project = computed(() => projects.byId(projectId.value));
const hydrated = ref(false);
/** The open delegate turn came back with no rows: its transcript is gone. */
const expired = ref(false);
/** The title is being edited: it shows as a field holding `draftName`. */
const renaming = ref(false);
const draftName = ref('');
const nameRef = ref<HTMLInputElement | null>(null);
/** A save is out: Enter followed by the field losing focus saves once. */
let saving = false;

// `bodyRef` is the scrollable wrapper (kept for scrollTop pinning);
// `turnsRef` is the DEDICATED surface container — kept separate from the
// loader's own Vue-rendered node so imperative host divs (turnDom.mount)
// never share a parent with vdom-owned siblings.
const bodyRef = ref<HTMLElement | null>(null);
const turnsRef = ref<HTMLElement | null>(null);
const backRef = ref<HTMLButtonElement | null>(null);
/** What had focus when the panel opened; it gets focus back on close. */
let opener: HTMLElement | null = null;

/** Back to the list, on the tab the thread is filed under. Any rename error
 *  still on the banner goes with it — the edit it belongs to is gone. */
function close(): void {
  session.dismissRenameError();
  if (!delegateMode.value) session.showList(archived.value);
  session.closeThreadPanel();
}

/** The head reads its label, project and archive state off the thread's
 *  latest block. */
function applyBlock(block: ConversationTurnBlock): void {
  heading.value = block.gist || quotePreview(block.preview) || 'Thread';
  archived.value = !!block.archived;
  projectId.value = block.project_id ?? null;
}

/** Edit the title in place, starting from the name it shows. An archived
 *  thread is offered no rename, so this is never reached with one open; the
 *  guard keeps a stale menu from opening the field anyway. */
function startRename(): void {
  if (archived.value) return;
  draftName.value = heading.value;
  renaming.value = true;
  void nextTick(() => {
    nameRef.value?.focus();
    nameRef.value?.select();
  });
}

/** Give up the edit — and the rename error it was answering, if the banner is
 *  holding one. */
function cancelRename(): void {
  renaming.value = false;
  session.dismissRenameError();
}

/** Keep the edited name. An empty or unchanged one keeps the old name; a
 *  refused one stays in the field, with the reason in the error banner. */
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

/** Tear down the panel's surface registration and unmount its rendered turn. */
function _teardownSurface(): void {
  unregisterSurface(PANEL_SURFACE_ID);
  if (turnsRef.value) clearSurfaceContainer(turnsRef.value);
  renaming.value = false;
  heading.value = 'Thread';
  archived.value = false;
  projectId.value = null;
  hydrated.value = false;
  expired.value = false;
}

/** (Re-)register the surface for the currently-open turn and fetch it. */
async function _openTurn(turnId: number, type: string): Promise<void> {
  _teardownSurface();
  await nextTick(); // let `v-if="open"` mount <aside> so turnsRef exists.
  if (!turnsRef.value || session.panelThreadId !== turnId || session.panelType !== type) return;
  backRef.value?.focus();

  registerSurface({
    id: PANEL_SURFACE_ID,
    type,
    container: turnsRef.value,
    component: TurnView,
    accepts: (id) => id === turnId,
  });

  session.threadExpanding = true;
  // Ticketed: opened on a running turn, this read can answer after the settle's
  // and would repaint "thinking…" on every surface (see turnDom's
  // `UpsertOptions.ticket`).
  const ticket = nextTicket();
  try {
    const block = await convoApi.thread(turnId, type);
    if (session.panelThreadId !== turnId || session.panelType !== type) return; // superseded
    // turn_id is only unique PER TYPE — trust the block's own authoritative
    // type over whatever this fetch was requested with, loudly on disagreement.
    if (block.type !== type) {
      console.warn(
        '[ThreadPanel] refetched turn', turnId, 'came back as type', block.type,
        'but was requested as', type, '— trusting the fetched type',
      );
    }
    applyBlock(block);
    // The thread's rich cards load before it renders, so they mount at their
    // own height and the pin to the bottom below holds.
    await preloadRichCards(block.messages.flatMap((m) => m.segments ?? []));
    if (session.panelThreadId !== turnId || session.panelType !== type) return; // superseded
    upsertTurnToSurfaces(block, block.type, { ticket });
    hydrated.value = true;
  } catch {
    if (session.panelThreadId !== turnId || session.panelType !== type) return; // superseded
    hydrated.value = true; // drop the skeleton — nothing more is coming
    session.errorMessage = 'Failed to load this thread';
  } finally {
    if (session.panelThreadId === turnId && session.panelType === type) {
      session.threadExpanding = false;
    }
  }
}

/** True while `target` is still the delegate turn the panel is open on. */
function isOpenDelegate(target: DelegateRef): boolean {
  const current = session.panelDelegate;
  return current != null && current.channel === target.channel && current.turn_id === target.turn_id;
}

/** (Re-)register the surface for a delegate turn — addressed by its channel,
 *  never by a type — and fetch it. */
async function _openDelegate(target: DelegateRef): Promise<void> {
  _teardownSurface();
  heading.value = session.panelDelegateTitle.trim() || subagentKind(delegateName(target.channel)).name;
  await nextTick(); // let `v-if="open"` mount <aside> so turnsRef exists.
  if (!turnsRef.value || !isOpenDelegate(target)) return;
  backRef.value?.focus();

  registerSurface({
    id: PANEL_SURFACE_ID,
    channel: target.channel,
    container: turnsRef.value,
    component: TurnView,
    accepts: (id) => id === target.turn_id,
  });

  const ticket = nextTicket(); // same race as `_open`, against the delegate's settle
  try {
    const block = await convoApi.delegateThread(target.turn_id, target.channel);
    if (!isOpenDelegate(target)) return; // superseded
    hydrated.value = true;
    expired.value = block.messages.length === 0;
    if (!expired.value) upsertDelegateTurn(block, { ticket });
  } catch (err) {
    if (!isOpenDelegate(target)) return; // superseded
    console.warn('[ThreadPanel] delegate turn', target.turn_id, 'on', target.channel, 'failed to load', err);
    hydrated.value = true; // drop the skeleton — nothing more is coming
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

watch(
  () => [session.panelThreadId, session.panelType, session.panelDelegate] as const,
  ([turnId, type, delegate]) => {
    if (delegate != null) {
      void _openDelegate(delegate);
      return;
    }
    if (turnId == null) {
      _teardownSurface();
      return;
    }
    void _openTurn(turnId, type);
  },
);

/** True when a 'turn-upserted' detail names the turn this panel is open on —
 *  a delegate turn by its channel, a thread by its type. */
function isPanelTurn(detail: { turnId: number; type?: string; channel?: string }): boolean {
  const target = session.panelDelegate;
  if (target != null) return detail.channel === target.channel && detail.turnId === target.turn_id;
  return detail.turnId === session.panelThreadId && detail.type === session.panelType;
}

// Follow live reply growth: pin the body to its bottom whenever the open
// turn re-renders (turnDom's 'turn-upserted' signal, dispatched after every
// DOM write — replaces the old watch on the buffer's block).
function onTurnUpserted(e: Event): void {
  if (!open.value) return;
  const detail = (
    e as CustomEvent<{ turnId: number; type?: string; channel?: string; block?: ConversationTurnBlock }>
  ).detail;
  if (!isPanelTurn(detail)) return;
  if (detail.block) applyBlock(detail.block); // a label landed, or an archive change
  expired.value = false;
  nextTick(() => {
    const el = bodyRef.value;
    if (el) el.scrollTop = el.scrollHeight;
  });
}

// A waiting row appears or is taken off as the backend's queue changes —
// follow it the way the open turn's growth is followed: pin the body to its
// bottom once the row has landed (or the space it freed has closed).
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
  if (e.key === 'Escape' && open.value) close();
}

onMounted(() => {
  void projects.load(); // the head's project label resolves through this list
  document.addEventListener('keydown', onKeydown);
  document.addEventListener('turn-upserted', onTurnUpserted);
  if (session.panelDelegate != null) void _openDelegate(session.panelDelegate);
  else if (session.panelThreadId != null) void _openTurn(session.panelThreadId, session.panelType);
});

onBeforeUnmount(() => {
  document.removeEventListener('keydown', onKeydown);
  document.removeEventListener('turn-upserted', onTurnUpserted);
  _teardownSurface();
});
</script>

<template>
  <section
    v-if="open"
    class="thread-panel"
    :aria-label="delegateMode ? `${heading} subagent transcript` : heading"
    :data-dock-scope="session.panelThreadId"
  >
    <header class="thread-panel__header">
      <button
        ref="backRef"
        class="thread-panel__back"
        type="button"
        aria-label="Back to threads"
        @click="close"
      >
        <ArrowLeft :size="16" />
        <span>Threads</span>
      </button>
      <span
        v-if="project"
        class="thread-panel__project"
        :style="{ background: `var(--project-${project.colour})` }"
        >{{ project.name }}</span>
      <!-- Escape stops here: it gives up the edit, not the thread. -->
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
        v-if="session.panelThreadId != null && hydrated"
        :turn-id="session.panelThreadId"
        :type="session.panelType"
        :archived="archived"
        :project-id="projectId"
        @rename="startRename"
      />
    </header>

    <!-- Only a thread has a dock to quote a reply into; a delegate transcript has none. -->
    <div
      ref="bodyRef"
      class="thread-panel__body"
      :data-quote-dock="session.panelThreadId != null ? 'thread_view_dock' : undefined"
    >
      <LoadingSkeleton v-if="!hydrated" class="thread-panel__loader" :rows="6" label="Loading thread" />
      <div v-else-if="expired" class="thread-panel__expired">
        <p class="thread-panel__expired-title">Transcript expired</p>
        <p class="thread-panel__expired-note">This subagent's transcript is no longer kept.</p>
      </div>
      <div ref="turnsRef" class="thread-panel__turns" />

      <!-- The person's own rows waiting on this thread's lane, at the very
           bottom of it — a running turn keeps growing above them. A delegate
           transcript has no lane, so nothing here. -->
      <PendingMessages v-if="pendingLane" :type="pendingLane.type" :thread-id="pendingLane.threadId" />
    </div>

    <!-- Errors show here whenever the panel has no dock of its own to show
         them in: a delegate transcript (the main dock is hidden while a thread
         is open, and a transcript has none of its own), or an archived thread.
         An open thread's own dock shows them itself. -->
    <DockError v-if="session.panelThreadId == null || archived" class="thread-panel__error" />

    <!-- Keyed by thread — its type and turn id, as a turn id is only unique
         within its type: the dock reads its thread's draft, model and level
         once as it mounts, so a switch to another thread mounts a fresh one.
         An archived thread gets no dock: nothing new can be sent into it until
         it is restored, so its place says why. -->
    <InputDock
      v-if="session.panelThreadId != null && !archived"
      :key="`${session.panelType}:${session.panelThreadId}`"
      dock-id="thread_view_dock"
      :turn-id="session.panelThreadId"
      :type="session.panelType"
    />
    <p v-else-if="archived" class="thread-panel__archived">Archived. Restore it to reply.</p>
  </section>
</template>

<style scoped lang="scss">
// The main area below the top bar, edge to edge: the thread list and its
// dock are hidden while this is open.
.thread-panel {
  position: fixed;
  inset: 56px 0 0;
  z-index: 120;
  display: flex;
  flex-direction: column;
  background: var(--surface);
  overflow: hidden;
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

.thread-panel__back:hover {
  color: var(--text);
  background: var(--surface-2);
}

.thread-panel__back:active {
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

// The project label before the title: the project's own fill, the theme's text.
.thread-panel__project {
  flex-shrink: 0;
  max-width: 40%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  padding: 2px var(--space-sm);
  border-radius: var(--radius);
  color: var(--text);
  font: 500 var(--fs-mono) var(--font-ui);
}

// The title as a field: the same type, in the control height.
.thread-panel__name {
  height: var(--control-h);
  margin-left: -12px;
}

.thread-panel__body {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: var(--space-md) 0 var(--space-lg);
}

// Panel placement of the shared error banner: it spans the panel with the
// dock's own gutter, since there is no composer here to line up with.
.thread-panel__error {
  flex-shrink: 0;
  max-width: none;
  margin: 0 var(--space-lg) var(--space-md);
}

// Where an archived thread's dock would be: the dock's gutter, and the dock's
// height is not owed to anything you can type into — it just says why.
.thread-panel__archived {
  margin: 0;
  padding: 12px 26px;
  flex-shrink: 0;
  color: var(--muted);
  font:
    400 var(--fs-body) var(--font-ui);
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
