<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import { ConfigType } from '@chalie/shared';
import { conversation as convoApi } from '../../api/conversation';
import type { ThreadBlock } from '../../api/conversation';
import { useProjectsStore } from '../../stores/projects';
import { useSessionStore } from '../../stores/session';
import { lsGet, lsSet } from '../../utils/storage';
import {
  clearHoveredDropProjectId,
  hoveredDropProjectId,
  isThreadDrag,
  setHoveredDropProjectId,
  threadDragSource,
} from '../../utils/threadDrag';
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
  colour: string | null;
}>();

const emit = defineEmits<{ block: [ThreadBlock] }>();

const PAGE_SIZE = 10;

const FOLDED_KEY = 'chalie:folded-groups';

const projects = useProjectsStore();
const session = useSessionStore();

const groupKey = String(props.projectId ?? 'none');
const surfaceId = `${THREAD_LIST_SURFACE_ID}:${groupKey}`;
const bodyId = `thread-group-${groupKey}`;

const rowsRef = ref<HTMLElement | null>(null);
const hasRows = ref(false);
const hasMore = ref(false);
const loadingOlder = ref(false);

let disposed = false;
let firstPage: Promise<void> = Promise.resolve();

function readFolded(): string[] {
  try {
    const folded = JSON.parse(lsGet(FOLDED_KEY) ?? '[]');
    return Array.isArray(folded) ? folded : [];
  } catch {
    return [];
  }
}

const open = ref(!readFolded().includes(groupKey));

function toggle(): void {
  const folded = new Set(readFolded());
  if (open.value) folded.add(groupKey);
  else folded.delete(groupKey);
  open.value = !open.value;
  lsSet(FOLDED_KEY, JSON.stringify([...folded]));
}

function keeps(block: ThreadBlock): boolean {
  const projectId = block.project_id ?? null;
  if (projectId !== null && projects.byId(projectId) === undefined) void projects.load();
  if (projectId !== props.projectId) return false;
  emit('block', block);
  return !!block.archived === props.archived;
}

function refreshHasRows(): void {
  hasRows.value = rowsRef.value?.querySelector('[data-thread-id]') != null;
}

function onTurnUpserted(): void {
  refreshHasRows();
}

async function _fetchAndUpsert(offset: number): Promise<boolean> {
  const { threads, has_more } = await convoApi.threads(
    PAGE_SIZE,
    offset,
    undefined,
    ConfigType.USER,
    props.archived,
    props.projectId ?? 'none',
  );
  if (disposed) return has_more;

  const ids = threads.map((t) => t.thread_id).filter((id): id is number => id != null);
  if (ids.length) {
    const ticket = nextTicket();
    const { blocks } = await convoApi.batch(ids, ConfigType.USER);
    if (disposed) return has_more;
    for (const block of blocks) {
      upsertTurnToSurfaces(block, ConfigType.USER, { ticket });
    }
  }
  return has_more;
}

async function fetchPage(): Promise<void> {
  const offset = rowsRef.value?.children.length ?? 0;
  hasMore.value = await _fetchAndUpsert(offset);
  refreshHasRows();
}

async function refresh(): Promise<void> {
  await firstPage;
  await _fetchAndUpsert(0);
  refreshHasRows();
}

async function showOlder(): Promise<void> {
  if (loadingOlder.value) return;
  loadingOlder.value = true;
  try {
    await fetchPage();
  } finally {
    loadingOlder.value = false;
  }
}

function ready(): Promise<void> {
  return firstPage;
}

defineExpose({ ready, refresh });

const dragSource = computed(() => threadDragSource());

const canDropHere = computed(
  () => dragSource.value !== null && dragSource.value.projectId !== props.projectId,
);

const isDropTarget = computed(
  () => canDropHere.value && hoveredDropProjectId() === props.projectId,
);

function acceptsDrag(ev: DragEvent): boolean {
  return canDropHere.value && isThreadDrag(ev);
}

function onDragOver(ev: DragEvent): void {
  if (!acceptsDrag(ev)) return;
  ev.preventDefault();
  if (ev.dataTransfer) ev.dataTransfer.dropEffect = 'move';
  setHoveredDropProjectId(props.projectId);
}

function onDragLeave(ev: DragEvent): void {
  const next = ev.relatedTarget;
  if (next === null) return;
  const section = ev.currentTarget;
  if (section instanceof HTMLElement && next instanceof Node && section.contains(next)) return;
  if (hoveredDropProjectId() === props.projectId) clearHoveredDropProjectId();
}

async function onDrop(ev: DragEvent): Promise<void> {
  if (!acceptsDrag(ev)) return;
  ev.preventDefault();
  const source = threadDragSource();
  if (!source) return;
  await session.setThreadProject(source.turnId, source.type, props.projectId);
}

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
  if (rowsRef.value) clearSurfaceContainer(rowsRef.value);
});
</script>

<template>
  <section
    v-show="hasRows || canDropHere"
    class="thread-group"
    :class="{ 'thread-group--drop': isDropTarget }"
    @dragover="onDragOver"
    @dragleave="onDragLeave"
    @drop="onDrop"
  >
    <div
      class="thread-group__bar"
      :class="{ 'project-tone': colour }"
      :style="colour ? { '--tone': `var(--project-${colour})` } : undefined"
    >
      <button
        type="button"
        class="thread-group__head"
        :aria-expanded="open"
        :aria-controls="bodyId"
        @click="toggle"
      >
        <Icon name="chevron-right" class="thread-group__chevron" :size="14" />
        <span class="thread-group__title">{{ title }}</span>
      </button>
      <button
        v-if="!archived"
        type="button"
        class="thread-group__new"
        :aria-label="`New thread in ${title}`"
        :title="`New thread in ${title}`"
        @click="session.openNewThread(projectId)"
      >
        <Icon name="plus" :size="14" />
      </button>
    </div>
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

.thread-group__bar {
  display: flex;
  align-items: stretch;
  border-radius: var(--radius);
}

.thread-group__bar:not(.project-tone) {
  background: var(--surface-2);
  color: var(--text);
}

.thread-group__bar.project-tone {
  box-shadow: inset 3px 0 0 var(--tone);
}

.thread-group__head {
  display: flex;
  flex: 1;
  min-width: 0;
  align-items: center;
  gap: var(--space-sm);
  min-height: var(--control-h);
  padding: 0 var(--space-sm);
  border-radius: var(--radius);
  color: inherit;
  font: 600 var(--fs-mono) / 1.618 var(--font-ui);
  letter-spacing: 0.04em;
  text-transform: uppercase;
  text-align: left;
  background: transparent;
}

.thread-group__new {
  display: flex;
  flex-shrink: 0;
  align-items: center;
  padding: 0 var(--space-sm);
  border-radius: var(--radius);
  color: inherit;
  background: transparent;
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
  align-self: flex-start;
  height: var(--control-h);
  padding: 0 10px 0 34px;
  border-radius: var(--radius);
  color: var(--muted);
  font: 500 var(--fs-mono) / 1 var(--font-ui);
  background: transparent;

  &:disabled {
    opacity: 0.5;
  }
}

@media (max-width: 600px) {
  .thread-group__older {
    padding-left: 28px;
  }
}

.thread-group__rows {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.thread-group--drop {
  outline: 2px dashed var(--pink-text);
  outline-offset: var(--space-xs);
  border-radius: var(--radius-card);
}
</style>
