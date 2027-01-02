<script setup lang="ts">
import { computed } from 'vue';
import { ConfigType } from '@chalie/shared';
import type { DelegateThreadBlock, ThreadBlock } from '../../api/conversation';
import { delegateState, liveTrailsFor } from '../../utils/liveActTrail';
import { useCompactionStore } from '../../stores/compaction';
import type { CompactionNote } from '../../stores/compaction';
import { useTurnsStore } from '../../stores/turns';
import TurnView from './TurnView.vue';

const props = withDefaults(
  defineProps<{
    block: ThreadBlock | DelegateThreadBlock;
    type?: string;
  }>(),
  { type: ConfigType.USER },
);

const channel = computed(() => props.block.channel ?? null);
const feed = computed(() => channel.value ?? props.type);
const lastTurn = computed(() => props.block.turns.at(-1) ?? null);

const turns = useTurnsStore();
const compaction = useCompactionStore();

const notesByTurn = computed<Record<number, CompactionNote[]>>(() => {
  const placed: Record<number, CompactionNote[]> = {};
  const ids = props.block.turns;
  if (channel.value != null || !ids.length) return placed;
  for (const note of compaction.notesFor(props.type, props.block.thread_id)) {
    const afterId = note.afterId;
    const at = afterId == null ? ids[ids.length - 1] : (ids.filter((id) => id <= afterId).at(-1) ?? ids[0]);
    (placed[at] ??= []).push(note);
  }
  return placed;
});

const subtasksRunning = computed(() =>
  [
    ...(props.block.working
      ? liveTrailsFor(feed.value, props.block.thread_id).flatMap((t) => t.pills.map((pill) => pill.delegate))
      : []),
    ...props.block.turns.flatMap((id) =>
      (turns.byId[id]?.messages ?? []).flatMap((message) => (message.tool_calls ?? []).map((chip) => chip.delegate)),
    ),
  ].some((delegate) => delegate != null && delegateState(delegate) === 'working'),
);
</script>

<template>
  <div
    class="thread-view"
    :data-thread-id="block.thread_id"
    :data-type="channel ? undefined : type"
    :data-channel="channel ?? undefined"
    :data-subtasks-running="subtasksRunning || undefined"
  >
    <TurnView
      v-for="id in block.turns"
      :key="id"
      :turn-id="id"
      :thread-id="block.thread_id"
      :type="type"
      :channel="channel"
      :live="block.working && id === lastTurn"
      :crashed="!!block.crashed && id === lastTurn"
      :crash-note="block.crash_note"
      :stopped="channel != null && !!block.cancelled && id === lastTurn"
      :notes="notesByTurn[id]"
    />
  </div>
</template>

<style scoped lang="scss">
.thread-view {
  display: flex;
  flex-direction: column;
}
</style>
