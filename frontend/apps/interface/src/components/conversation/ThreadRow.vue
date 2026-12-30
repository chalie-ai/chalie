<script setup lang="ts">
import { computed } from 'vue';
import { ConfigType, useAsksStore } from '@chalie/shared';
import type { ThreadBlock } from '../../api/conversation';
import { useSessionStore } from '../../stores/session';
import { quotePreview } from '../../utils/quoteBlocks';
import { THREAD_DND_MIME, beginThreadDrag, endThreadDrag } from '../../utils/threadDrag';
import ThreadMenu from './ThreadMenu.vue';

const props = withDefaults(
  defineProps<{ block: ThreadBlock; type?: string }>(),
  { type: ConfigType.USER },
);

const session = useSessionStore();
const asks = useAsksStore();

const hasAsk = computed<boolean>(() =>
  asks.inline.some(
    (a) => a.data.origin?.thread_id === props.block.thread_id && a.data.origin.type === props.type,
  ),
);

const title = computed(() => props.block.gist || quotePreview(props.block.preview) || 'Conversation');

const isCurrent = computed(
  () => session.panelThreadId === props.block.thread_id && session.panelType === props.type,
);

function open(): void {
  session.openThreadPanel(props.block.thread_id, props.type);
}

function onDragStart(ev: DragEvent): void {
  if (!ev.dataTransfer) return;
  ev.dataTransfer.setData(THREAD_DND_MIME, '1');
  ev.dataTransfer.effectAllowed = 'move';
  beginThreadDrag(props.block, props.type);
}

function onDragEnd(): void {
  endThreadDrag();
}
</script>

<template>
  <div
    class="thread-row"
    :class="{ 'thread-row--ask': hasAsk, 'thread-row--current': isCurrent }"
    role="button"
    tabindex="0"
    :draggable="!block.archived"
    :data-thread-id="block.thread_id"
    :data-type="type"
    :aria-current="isCurrent ? 'true' : undefined"
    @click="open"
    @keydown.enter.prevent="open"
    @keydown.space.prevent="open"
    @dragstart="onDragStart"
    @dragend="onDragEnd"
  >
    <span class="thread-row__dot"><span class="thread-row__state"></span></span>
    <div class="thread-row__main">
      <div class="thread-row__top">
        <span class="thread-row__title">{{ title }}</span>
        <ThreadMenu
          v-if="isCurrent"
          class="thread-row__menu"
          draggable="false"
          trigger-icon="ellipsis"
          :turn-id="block.thread_id"
          :type="type"
          :archived="!!block.archived"
          :project-id="block.project_id ?? null"
          :title="title"
          @rename="session.requestRename()"
          @dragstart.stop.prevent
          @keydown.stop
        />
      </div>
    </div>
  </div>
</template>

<style lang="scss">
.thread-row {
  display: grid;
  grid-template-columns: 8px 1fr;
  align-items: center;
  column-gap: 10px;
  min-height: 26px;
  padding: 0 10px 0 16px;
  background: var(--surface);
  border-radius: var(--radius-card);
  cursor: pointer;
}

.thread-row:hover {
  background: var(--surface-2);
}

.thread-row:focus-visible {
  outline: 1.5px solid var(--muted);
}

.thread-row--current {
  background: var(--surface-2);
}

.thread-row--current .thread-row__title {
  color: var(--text);
}

.thread-row__main {
  min-width: 0;
}

.thread-row__top {
  display: flex;
  align-items: baseline;
  gap: 8px;
  min-width: 0;
}

.thread-row .thread-row__menu {
  align-self: center;
}

.thread-row .thread-row__menu .thread-menu__trigger {
  width: 20px;
  height: 20px;
}

.thread-row__title {
  flex: 1;
  min-width: 0;
  font-size: var(--fs-mono);
  line-height: 1.618;
  font-weight: 500;
  color: var(--muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.thread-row__dot {
  position: relative;
  box-sizing: content-box;
  width: 7px;
  height: 7px;
  padding: 0.5px;
  justify-self: center;
  border-radius: 50%;
  background: transparent;
  background-clip: content-box;
}

.thread-row[data-done] .thread-row__dot {
  background-color: var(--text);
}

.thread-row[data-done] .thread-row__title {
  color: var(--text);
}

.thread-row[data-working] .thread-row__dot {
  background-color: var(--pink);
  animation: working 1.4s ease-in-out infinite;
}

.thread-row.thread-row--ask .thread-row__dot {
  background-color: var(--pink);
  animation: none;
}

.thread-row__state {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
}

.thread-row:is([data-done], [data-working], .thread-row--ask) .thread-row__dot:hover .thread-row__state {
  width: auto;
  height: auto;
  overflow: visible;
  clip-path: none;
  left: calc(100% + 4px);
  top: 50%;
  translate: 0 -50%;
  z-index: 1;
  padding: 2px 6px;
  background: linear-gradient(var(--surface-2) 0 0) var(--surface);
  color: var(--text);
  font-family: var(--font-ui);
  font-size: var(--fs-mono);
  border-radius: var(--radius);
  pointer-events: none;
}

.thread-row[data-done] .thread-row__state::before {
  content: 'Unread';
}

.thread-row[data-working] .thread-row__state::before {
  content: 'Working';
}

.thread-row.thread-row--ask .thread-row__state::before {
  content: 'Waiting on you';
}

@media (max-width: 600px) {
  .thread-row {
    padding: 0 6px 0 10px;
  }
}
</style>
