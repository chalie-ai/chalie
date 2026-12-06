<!-- The threads filed under one project, or under none (Uncategorised), below a
     header that folds the group. It pages itself: the newest 10 first, newest
     at the bottom, and "Show older" at its top lists the next 10 above. Hidden
     while it holds no thread. -->
<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue';
import { ConfigType } from '@chalie/shared';
import { ChevronRight } from '@lucide/vue';
import { conversation as convoApi } from '../../api/conversation';
import type { ConversationTurnBlock } from '../../api/conversation';
import { useProjectsStore } from '../../stores/projects';
import { lsGet, lsSet } from '../../utils/storage';
import {
  clearSurfaceContainer,
  registerSurface,
  unregisterSurface,
  upsertTurnToSurfaces,
  nextTicket,
  THREAD_LIST_SURFACE_ID,
} from '../../utils/turnDom';
import ThreadRow from './ThreadRow.vue';

const props = defineProps<{
  projectId: number | null;
  archived: boolean;
  title: string;
  /** The project's colour key; null is the neutral Uncategorised fill. */
  colour: string | null;
}>();

/** Every block filed under THIS group's project, whatever its archived flag —
 *  emitted synchronously from `keeps`, BEFORE the render, so the feed can tell
 *  a thread leaving or joining the list. */
const emit = defineEmits<{ block: [ConversationTurnBlock] }>();

const PAGE_SIZE = 10;

/** The group keys whose fold is remembered; a group not listed is open. */
const FOLDED_KEY = 'chalie:folded-groups';

const projects = useProjectsStore();

const groupKey = String(props.projectId ?? 'none');
const surfaceId = `${THREAD_LIST_SURFACE_ID}:${groupKey}`;
const bodyId = `thread-group-${groupKey}`;

// The rows container stays mounted while the group is folded (v-show, never
// v-if) so its surface keeps receiving rows.
const rowsRef = ref<HTMLElement | null>(null);
// Whether this group holds a thread: while it holds none it shows nothing,
// header included.
const hasRows = ref(false);
const hasMore = ref(false);
const loadingOlder = ref(false);

// Set once the component is gone: a page still in flight must not render into
// a container that no longer exists.
let disposed = false;
// The first page's load, started in onMounted and handed back by `ready()`.
let firstPage: Promise<void> = Promise.resolve();

/** The folded groups as stored. Only folded ones are recorded, so a malformed
 *  or non-array value reads as none folded. */
function readFolded(): string[] {
  try {
    const folded = JSON.parse(lsGet(FOLDED_KEY) ?? '[]');
    return Array.isArray(folded) ? folded : [];
  } catch {
    return [];
  }
}

// Groups start open; the fold is what is remembered.
const open = ref(!readFolded().includes(groupKey));

/** Fold or unfold this group, rewriting the whole array from a fresh read —
 *  every group shares the one key. */
function toggle(): void {
  const folded = new Set(readFolded());
  if (open.value) folded.add(groupKey);
  else folded.delete(groupKey);
  open.value = !open.value;
  lsSet(FOLDED_KEY, JSON.stringify([...folded]));
}

/** This surface's filter: a thread belongs here while its project is this
 *  group's, and stays on the list only under the tab its archived flag matches. */
function keeps(block: ConversationTurnBlock): boolean {
  const projectId = block.project_id ?? null;
  // A project made elsewhere: re-reading the list mounts its group. `load` is
  // single-flight, so the other groups' identical call collapses into it.
  if (projectId !== null && projects.byId(projectId) === undefined) void projects.load();
  if (projectId !== props.projectId) return false;
  emit('block', block);
  return !!block.archived === props.archived;
}

function refreshHasRows(): void {
  hasRows.value = rowsRef.value?.querySelector('[data-turn-id]') != null;
}

// turnDom dispatches 'turn-upserted' after every render (load, live refetch):
// track whether this group still has a row.
function onTurnUpserted(): void {
  refreshHasRows();
}

async function fetchPage(): Promise<void> {
  // The offset is the rows this group already lists, so a thread moving in or
  // out of it — a re-filing, or new activity reordering its page — can never
  // make the next page skip one.
  const offset = rowsRef.value?.children.length ?? 0;
  const { threads, has_more } = await convoApi.threads(
    PAGE_SIZE,
    offset,
    undefined,
    ConfigType.USER,
    props.archived,
    props.projectId ?? 'none',
  );
  if (disposed) return;
  hasMore.value = has_more;

  const ids = threads.map((t) => t.turn_id).filter((id): id is number => id != null);
  if (ids.length) {
    // Ticketed: a running turn in this page can settle while the read is out,
    // and its settle must not be repainted by this older snapshot (see turnDom's
    // `UpsertOptions.ticket`).
    const ticket = nextTicket();
    const { blocks } = await convoApi.batch(ids, ConfigType.USER);
    if (disposed) return;
    for (const block of blocks) {
      upsertTurnToSurfaces(block, ConfigType.USER, { ticket });
    }
  }
  refreshHasRows();
}

/** "Show older": the next 10, above everything already listed. */
async function showOlder(): Promise<void> {
  if (loadingOlder.value) return;
  loadingOlder.value = true;
  try {
    await fetchPage();
  } finally {
    loadingOlder.value = false;
  }
}

/** The first page's load, for the feed's history loader. */
function ready(): Promise<void> {
  return firstPage;
}

defineExpose({ ready });

onMounted(() => {
  if (rowsRef.value) {
    registerSurface({
      id: surfaceId,
      type: ConfigType.USER,
      container: rowsRef.value,
      component: ThreadRow,
      order: 'activity',
      keeps,
    });
  }

  document.addEventListener('turn-upserted', onTurnUpserted);
  firstPage = fetchPage();
});

onBeforeUnmount(() => {
  disposed = true;
  document.removeEventListener('turn-upserted', onTurnUpserted);
  unregisterSurface(surfaceId);
  // Unmount the rows turnDom rendered here, rather than let them leak when Vue
  // drops the container (ThreadPanel's `_teardownSurface` does the same).
  if (rowsRef.value) clearSurfaceContainer(rowsRef.value);
});
</script>

<template>
  <section v-show="hasRows" class="thread-group">
    <button
      type="button"
      class="thread-group__head"
      :aria-expanded="open"
      :aria-controls="bodyId"
      :style="{ background: colour ? `var(--project-${colour})` : 'var(--surface-2)' }"
      @click="toggle"
    >
      <ChevronRight class="thread-group__chevron" :size="14" aria-hidden="true" />
      <span class="thread-group__title">{{ title }}</span>
    </button>
    <div v-show="open" :id="bodyId" class="thread-group__body">
      <button
        v-if="hasMore"
        type="button"
        class="thread-group__older"
        :disabled="loadingOlder"
        @click="showOlder"
      >
        Show older
      </button>
      <div ref="rowsRef" class="conversation-spine__turns thread-group__rows" />
    </div>
  </section>
</template>

<style scoped lang="scss">
.thread-group {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

// The group's header is its fold control: the project's own fill, the theme's
// text on top. 7pt on a golden line (φ ≈ 1.618), 3pt above and below — a step
// under its threads' 8pt titles.
.thread-group__head {
  display: flex;
  align-items: center;
  gap: var(--space-sm);
  width: 100%;
  padding: 3pt var(--space-sm);
  border-radius: var(--radius);
  color: var(--text);
  font: 600 7pt / 1.618 var(--font-ui);
  text-align: left;
}

.thread-group__chevron {
  flex-shrink: 0;
}

.thread-group__head[aria-expanded='true'] .thread-group__chevron {
  transform: rotate(90deg);
}

.thread-group__title {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.thread-group__body {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.thread-group__older {
  align-self: center;
  height: 28px;
  padding: 0 10px;
  border-radius: 4px;
  color: var(--muted);
  font: 500 var(--fs-mono) / 1 var(--font-ui);

  &:disabled {
    opacity: 0.5;
  }
}

.thread-group__rows {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
</style>
