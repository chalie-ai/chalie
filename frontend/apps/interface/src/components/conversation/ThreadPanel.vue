<!-- One component, two views, told apart by its `mode` prop:
       mode="thread"    the open thread — one thread in full, beside the thread
                        list it can dock as a left sidebar, with that sidebar's
                        toggle, its project's own menu of threads, rename and
                        reply dock;
       mode="delegate"  one subagent's transcript — a watch-only SIDE POP-OUT
                        (no reply) that overlays whatever is open: the thread
                        that spawned it stays open and visible underneath, as
                        does the home list when the pop-out was opened there.
     App.vue mounts one instance of each, and each registers its body as its
     own DOM-contract surface (D14) — two live panels must never share a
     surface id — and fetches its own turn via REST, no buffer read. -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, provide, ref, watch } from 'vue';
import { LoadingSkeleton } from '@chalie/shared';
import { ArrowLeft, PanelLeft, Square, X } from '@lucide/vue';
import { ConfigType } from '@chalie/shared';
import type { DelegateRef } from '@chalie/shared';
import type { ConversationTurnBlock, DelegateTurnBlock } from '../../api/conversation';
import { useSessionStore } from '../../stores/session';
import { usePendingStore } from '../../stores/pending';
import { useProjectsStore } from '../../stores/projects';
import { useAgentsStore } from '../../stores/agents';
import { delegateState } from '../../utils/liveActTrail';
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
import ProjectThreadsMenu from './ProjectThreadsMenu.vue';
import InputDock from '../layout/InputDock.vue';
import { HAS_DOCK } from '../../utils/hasDock';
import { useThreadSidebarStore } from '../../stores/threadSidebar';
import DockError from '../layout/DockError.vue';

// Each view registers its OWN surface id: with a thread open and a subagent's
// pop-out above it, two live panels must never share one (turnDom's registry
// is keyed by id).
const THREAD_SURFACE_ID = 'thread-panel';
const DELEGATE_SURFACE_ID = 'delegate-pop-out';

const props = withDefaults(defineProps<{ mode?: 'thread' | 'delegate' }>(), { mode: 'thread' });

/** Which view this instance renders — fixed for its whole life, since App.vue
 *  mounts one instance per view. Everything below that differs between the two
 *  (its surface, its header, its dock, what it watches) branches on this, never
 *  on what the store happens to hold. */
const delegateMode = props.mode === 'delegate';

/** The surface id this instance registers/unregisters. */
const surfaceId = delegateMode ? DELEGATE_SURFACE_ID : THREAD_SURFACE_ID;

const session = useSessionStore();
const projects = useProjectsStore();
const agents = useAgentsStore();
const sidebar = useThreadSidebarStore();

/** Whether THIS view has something to show: the thread instance follows the
 *  open thread, the pop-out instance the open subagent transcript. */
const open = computed(() => (delegateMode ? session.panelDelegate != null : session.threadOpen));

/** The open thread's lane, or none: the rows waiting at the thread's bottom
 *  are the person's own replies into it. A delegate transcript is not a
 *  typed thread — it has no lane of its own (and no dock to reply from). */
const pendingLane = computed(() =>
  delegateMode || session.panelThreadId == null
    ? null
    : { type: session.panelType, threadId: session.panelThreadId },
);

const heading = ref('Thread');
/** Whether the open thread is archived: its head offers Restore then, and
 *  back returns to the Archived tab. */
const archived = ref(false);

// Replies here offer a speaker button only while this panel has an input dock
// (the TTS player lives in one): not for an archived thread or a transcript.
provide(HAS_DOCK, computed(() => !delegateMode && session.panelThreadId != null && !archived.value));
/** The project the open thread is filed under; null is Uncategorised. */
const projectId = ref<number | null>(null);
/** Its label, once the projects list has resolved the id. */
const project = computed(() => projects.byId(projectId.value));
const hydrated = ref(false);
/** The open delegate turn came back with no rows: its transcript is gone. */
const expired = ref(false);
/** Whether the transcript read found that subagent still running — where the
 *  pop-out's Stop control comes from, until the subagent's own execution
 *  frames take over (see `running`). */
const blockWorking = ref(false);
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
/** The thread header's lead control: the toggle for the thread sidebar, which
 *  takes the place the old back-to-the-list button used to hold. */
const toggleRef = ref<HTMLButtonElement | null>(null);
/** The pop-out's close button — its lead control when it has no parent to name. */
const closeRef = ref<HTMLButtonElement | null>(null);
/** What had focus when the panel opened; it gets focus back on close. */
let opener: HTMLElement | null = null;

/** Focus the control this view's header leads with: a thread's sidebar toggle,
 *  a pop-out's parent button, or — with no parent to name — its close button. */
function focusLeadControl(): void {
  const lead = delegateMode ? (backRef.value ?? closeRef.value) : toggleRef.value;
  lead?.focus();
}

/** A thread's close: back to the list, on the tab the thread is filed under,
 *  and the subagent pop-out above it goes too. Any rename error still on the
 *  banner goes with the panel — the edit it belongs to is gone. */
function close(): void {
  session.dismissRenameError();
  session.showList(archived.value);
  session.closeThreadPanel();
}

/** A pop-out's close: ONLY the pop-out. The thread (or the list) underneath is
 *  left exactly as it was. */
function closePopOut(): void {
  session.closeDelegatePanel();
}

/** The thread list, docked on the left of this panel on a wide screen and
 *  sliding over it below the breakpoint, where it is the way back to the list. */
const sidebarShowing = computed(() => sidebar.showing);

/** The header's toggle: expand or collapse the docked list, or open and close
 *  the overlay. Closing the overlay hands focus back to this control, so the
 *  way out of a closed overlay is the control that opened it. */
function toggleSidebar(): void {
  sidebar.toggle();
  if (!sidebar.showing) toggleRef.value?.focus();
}

/** The agent whose transcript the pop-out shows, found by its channel. The
 *  agents store lists only agents still running or waiting, so a subagent that
 *  has ended has no row — the pop-out then names its parent by the thread it
 *  was opened over, if any. */
const agent = computed(() =>
  delegateMode
    ? (agents.active.find((row) => row.channel === session.panelDelegate?.channel) ?? null)
    : null,
);

/** The thread that launched the open subagent — what the pop-out's parent
 *  button opens, and what it is labelled with. Its own agent row names the
 *  spawning turn (and the type its spawning channel implies: `schedule` is the
 *  backend's name for the scheduled kind); with no row, the thread open
 *  underneath the pop-out is the one it was opened from. Null when neither
 *  names a thread, and the pop-out offers no parent to go back to. */
const parent = computed<{ turn_id: number; type: string } | null>(() => {
  if (!delegateMode) return null;
  const row = agent.value;
  if (row != null) {
    return {
      turn_id: row.spawned_in_turn,
      type: row.spawned_by_channel === 'schedule' ? ConfigType.SCHEDULED : ConfigType.USER,
    };
  }
  return session.panelThreadId == null
    ? null
    : { turn_id: session.panelThreadId, type: session.panelType };
});

/** The parent's title as the client already holds it — the heading of the very
 *  thread that is open under the pop-out — falling back to a plain "Thread". */
const parentTitle = computed(() => {
  const p = parent.value;
  if (p == null) return '';
  return p.turn_id === session.panelThreadId && p.type === session.panelType
    ? session.panelTitle.trim() || 'Thread'
    : 'Thread';
});

/** Whether the subagent in the pop-out still runs: the transcript read's own
 *  answer, replaced by the subagent's execution frames as they land — the same
 *  status its call's mark reads (liveActTrail's `delegateState`). */
const running = computed(() => {
  const target = session.panelDelegate;
  if (target == null) return false;
  return delegateState({ ...target, working: blockWorking.value }) === 'working';
});

/** Close the pop-out and open the thread that launched the subagent. */
function openParentThread(): void {
  const p = parent.value;
  if (p == null) return;
  session.closeDelegatePanel();
  session.openThreadPanel(p.turn_id, p.type);
}

/** Stop the subagent the pop-out shows — the very stop its live line used to
 *  carry: `session.requestStop` on its ref, i.e. DELETE
 *  /api/threads/<turn_id>?channel=<channel>. The control stays while it runs:
 *  a refused stop leaves the subagent running and the control in place, and the
 *  post-stop re-read of the block is what takes it away. */
async function stopSubagent(): Promise<void> {
  const target = session.panelDelegate;
  if (target == null) return;
  await session.requestStop(target);
}

/** The head reads its label, project and archive state off the thread's
 *  latest block. */
function applyBlock(block: ConversationTurnBlock): void {
  heading.value = block.gist || quotePreview(block.preview) || 'Thread';
  archived.value = !!block.archived;
  projectId.value = block.project_id ?? null;
  // Only the thread view ever reads a block here, and its heading is published
  // for the subagent pop-out above it to name its parent with.
  session.panelTitle = heading.value;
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
  unregisterSurface(surfaceId);
  if (turnsRef.value) clearSurfaceContainer(turnsRef.value);
  renaming.value = false;
  heading.value = 'Thread';
  archived.value = false;
  projectId.value = null;
  hydrated.value = false;
  expired.value = false;
  blockWorking.value = false;
  if (!delegateMode) session.panelTitle = '';
}

/** (Re-)register the surface for the currently-open turn and fetch it. */
async function _openTurn(turnId: number, type: string): Promise<void> {
  _teardownSurface();
  await nextTick(); // let `v-if="open"` mount <aside> so turnsRef exists.
  if (!turnsRef.value || session.panelThreadId !== turnId || session.panelType !== type) return;
  focusLeadControl();

  registerSurface({
    id: surfaceId,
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
  focusLeadControl();

  registerSurface({
    id: surfaceId,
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
    // Whether it is still running is the pop-out's Stop control's starting
    // answer; its own execution frames, and every later re-read of the block,
    // replace it.
    blockWorking.value = block.working;
    expired.value = block.messages.length === 0;
    if (!expired.value) upsertDelegateTurn(block, { ticket });
  } catch (err) {
    if (!isOpenDelegate(target)) return; // superseded
    console.warn('[ThreadPanel] delegate turn', target.turn_id, 'on', target.channel, 'failed to load', err);
    hydrated.value = true; // drop the skeleton — nothing more is coming
    session.errorMessage = 'Failed to load this transcript';
  }
}

// App keeps both instances mounted; each one's `open` is its own view's, and
// the control that opened it (a list row, a call pill, an Activity row) gets
// focus back when that view closes.
watch(open, (isOpen) => {
  if (isOpen) {
    opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    return;
  }
  if (opener?.isConnected) opener.focus();
  opener = null;
});

// Each instance watches ONLY what its own view shows. A subagent opening is
// none of the thread panel's business: the thread it was opened from stays
// open, rendered, underneath the pop-out.
if (delegateMode) {
  watch(
    () => session.panelDelegate,
    (delegate) => {
      if (delegate == null) {
        _teardownSurface(); // the pop-out closed; its surface goes with it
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
}

/** True when a 'turn-upserted' detail names the turn this panel is open on —
 *  a delegate turn by its channel, a thread by its type. */
function isPanelTurn(detail: { turnId: number; type?: string; channel?: string }): boolean {
  if (delegateMode) {
    const target = session.panelDelegate;
    return target != null && detail.channel === target.channel && detail.turnId === target.turn_id;
  }
  return detail.turnId === session.panelThreadId && detail.type === session.panelType;
}

/** A delegate read's block is the one with no ConfigType — it answers with its
 *  channel instead. Only a typed block may feed the thread head. */
function isDelegateBlock(block: ConversationTurnBlock | DelegateTurnBlock): block is DelegateTurnBlock {
  return block.type === null;
}

// Follow live reply growth: pin the body to its bottom whenever the open
// turn re-renders (turnDom's 'turn-upserted' signal, dispatched after every
// DOM write — replaces the old watch on the buffer's block).
function onTurnUpserted(e: Event): void {
  if (!open.value) return;
  const detail = (
    e as CustomEvent<{
      turnId: number;
      type?: string;
      channel?: string;
      block?: ConversationTurnBlock | DelegateTurnBlock;
    }>
  ).detail;
  if (!isPanelTurn(detail)) return;
  if (delegateMode) {
    // A delegate block re-landing is where the pop-out learns the subagent
    // stopped or settled — its own heading never comes off the block.
    if (detail.block) blockWorking.value = detail.block.working;
  } else if (detail.block && !isDelegateBlock(detail.block)) {
    applyBlock(detail.block); // a label landed, or an archive change
  }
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

/** Escape. A subagent pop-out open on top takes it, and closes only itself:
 *  the thread under it — or the list — stays open. While a pop-out is up the
 *  thread panel is offered nothing, so Escape never reaches past the pop-out. */
function onKeydown(e: KeyboardEvent): void {
  if (e.key !== 'Escape' || !open.value) return;
  if (!delegateMode && session.panelDelegate != null) return;
  if (delegateMode) {
    closePopOut();
    return;
  }
  // The list open over the thread on a narrow screen takes Escape first: it
  // goes away and the thread stays, with focus back on the toggle that opened
  // it. Only the second Escape closes the thread.
  if (sidebar.overlay) {
    sidebar.closeOverlay();
    return;
  }
  close();
}

onMounted(() => {
  if (!delegateMode) void projects.load(); // the head's project label resolves through this list
  document.addEventListener('keydown', onKeydown);
  document.addEventListener('turn-upserted', onTurnUpserted);
  if (delegateMode) {
    if (session.panelDelegate != null) void _openDelegate(session.panelDelegate);
  } else if (session.panelThreadId != null) {
    void _openTurn(session.panelThreadId, session.panelType);
  }
});

// The store moves focus between the two ends of the sidebar — into the list as
// the overlay opens, back to this toggle as it closes — so it needs this
// instance's control, and nothing once this instance is gone.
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
      <!-- A thread's head: the toggle for the thread list — docked on the left
           of this panel here, an overlay below the breakpoint, where it is the
           way back to the list — then the project it
           is filed under, which opens that project's own threads, its title (as
           a rename field while editing) and its menu. A thread filed under no
           project shows nothing in that place. -->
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
          <PanelLeft :size="16" aria-hidden="true" />
        </button>
        <ProjectThreadsMenu v-if="project" :project="project" />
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
      </template>

      <!-- A subagent pop-out's head: no way back to the list — it is not a
           replacement for what is open. In that place, the thread that launched
           the subagent: clicking closes the pop-out and opens that thread. Then
           the subagent's own title, its Stop while it runs (the ONLY stop it
           has — its live line carries none), and a close that leaves what is
           underneath open. -->
      <template v-else>
        <button
          v-if="parent"
          ref="backRef"
          class="thread-panel__back"
          type="button"
          :aria-label="`Back to thread: ${parentTitle}`"
          @click="openParentThread"
        >
          <ArrowLeft :size="16" />
          <span>{{ parentTitle }}</span>
        </button>
        <span class="thread-panel__title">{{ heading }}</span>
        <button
          v-if="running"
          class="thread-panel__stop"
          type="button"
          aria-label="Stop subagent"
          title="Stop subagent"
          @click="stopSubagent"
        >
          <Square :size="12" fill="currentColor" aria-hidden="true" />
          <span>Stop subagent</span>
        </button>
        <button
          ref="closeRef"
          class="thread-panel__close"
          type="button"
          aria-label="Close subagent"
          @click="closePopOut"
        >
          <X :size="16" />
        </button>
      </template>
    </header>

    <!-- Only a thread has a dock to quote a reply into; a delegate transcript has none. -->
    <div
      ref="bodyRef"
      class="thread-panel__body"
      :data-quote-dock="!delegateMode && session.panelThreadId != null ? 'thread_view_dock' : undefined"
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

    <!-- Errors show here whenever this view has no dock of its own to show
         them in: a subagent pop-out (it has no dock at all), or an archived
         thread. An open thread's own dock shows them itself. -->
    <DockError
      v-if="delegateMode || session.panelThreadId == null || archived"
      class="thread-panel__error"
    />

    <!-- Keyed by thread — its type and turn id, as a turn id is only unique
         within its type: the dock reads its thread's draft, model and level
         once as it mounts, so a switch to another thread mounts a fresh one.
         An archived thread gets no dock: nothing new can be sent into it until
         it is restored, so its place says why. -->
    <InputDock
      v-if="!delegateMode && session.panelThreadId != null && !archived"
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

// The thread list docked beside it on the left: the panel starts after the
// sidebar's width, and its reading column centres in what is left. The token is
// the sidebar's own width (styles/interface.scss) — the two must agree.
.thread-panel--docked {
  left: var(--thread-sidebar-width);
}

// A subagent's transcript is a side read, not a working thread: it pops out on
// the right, OVER whatever is open. The thread that spawned it — or the home
// list it was opened from — stays open and in view under it, so this sits above
// the thread panel (120) and below the side drawers (199/200). Narrow enough
// to keep that context, full width on a small screen.
.thread-panel--delegate {
  inset: 56px 0 0 auto;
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

// The sidebar toggle is an icon alone: the word "Threads" no longer heads an
// open thread.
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

// The pop-out's parent button stands where a thread's sidebar toggle is. Its
// title is any length, so it gives way to an ellipsis rather than
// pushing the subagent's own title and the pop-out's controls out of the head.
.thread-panel--delegate .thread-panel__back {
  max-width: 45%;
  min-width: 0;
}

.thread-panel--delegate .thread-panel__back span {
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

// A phone has no room for the pop-out's head on one line. The thread that
// launched the subagent and the close share the first line, the subagent's own
// title and its Stop the second, each a step down the type scale.
@media (max-width: 640px) {
  .thread-panel--delegate .thread-panel__header {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    grid-template-areas:
      'back close'
      'title stop';
    align-items: center;
    gap: var(--read-gap-xs, 6px) var(--read-gap-sm, 10px);
    height: auto;
    padding: var(--read-gap-sm, 10px) var(--space-md);
  }

  .thread-panel--delegate .thread-panel__back {
    grid-area: back;
    justify-self: start;
    max-width: 100%;
    margin-left: -6px;
    padding: 4px 6px;
    font-size: var(--fs-mono);
  }

  .thread-panel--delegate .thread-panel__close {
    grid-area: close;
  }

  .thread-panel--delegate .thread-panel__title {
    grid-area: title;
    font-size: var(--fs-body);
  }

  .thread-panel--delegate .thread-panel__stop {
    grid-area: stop;
    padding: 4px 8px;
    font-size: var(--fs-mono);
  }
}

// Stop the subagent the pop-out shows — its ONLY stop, since its live line
// carries none. As quiet as the back control until you reach for it.
.thread-panel__stop {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 5px 9px;
  background: none;
  border: 0;
  border-radius: var(--radius);
  color: var(--muted);
  font:
    500 var(--fs-body) var(--font-ui);
  cursor: pointer;
}

.thread-panel__stop:hover {
  color: var(--text);
  background: var(--surface-2);
}

.thread-panel__stop:active {
  translate: 0 1px;
}

// Close the pop-out — and nothing underneath it.
.thread-panel__close {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  padding: 5px;
  background: none;
  border: 0;
  border-radius: var(--radius);
  color: var(--muted);
  cursor: pointer;
}

.thread-panel__close:hover {
  color: var(--text);
  background: var(--surface-2);
}

.thread-panel__close:active {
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
