<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from 'vue';
import { readDomContext } from '../../utils/domContext';
import { lastUserText } from '../../utils/turnDom';
import type { LiveToolPill } from '../../utils/liveActTrail';
import type { StepCall, StepWork } from '../../utils/turnSteps';
import { useSessionStore } from '../../stores/session';
import {
  AskCodeEntry,
  actionLabel,
  CODE_ASK_WORDS,
  useAsksStore,
  waitedSeconds,
  type InlineAsk,
} from '@chalie/shared';
import ThinkingAndCalls from './ThinkingAndCalls.vue';

const props = withDefaults(
  defineProps<{
    pills?: LiveToolPill[];
    work?: StepWork | null;
    undoable?: boolean;
    stopControl?: boolean;
    ask?: InlineAsk | null;
    repliesLate?: boolean;
    hideThinking?: boolean;
    liveThinking?: string;
  }>(),
  { pills: () => [], work: null, undoable: true, stopControl: true, ask: null, repliesLate: false, hideThinking: false, liveThinking: '' },
);

const session = useSessionStore();
const asks = useAsksStore();
const rootRef = ref<HTMLElement | null>(null);

const askLabel = computed(() => {
  if (props.ask == null || props.ask.kind === 'question') return null;
  if (props.ask.kind === 'code') return CODE_ASK_WORDS[props.ask.data.service].heading;
  return props.ask.data.summary || actionLabel(props.ask.data.action_id);
});

const work = computed<StepWork>(() => ({
  id: props.work?.id,
  thinking: props.work?.thinking,
  tool_calls: [
    ...(props.work?.tool_calls ?? []),
    ...props.pills.map((p): StepCall => ({
      id: Number(p.id),
      tool_name: p.name,
      params: p.params,
      summary: p.summary ?? '',
      state: p.resolved ? (p.ok ? 'done' : 'error') : 'started',
      delegate: p.delegate,
    })),
  ],
}));

const now = ref(Date.now());
let timer: ReturnType<typeof setInterval> | undefined;

watch(
  () => props.ask?.ask_id,
  (askId, prevId) => {
    if (prevId) asks.unmarkShown(prevId);
    if (askId) asks.markShown(askId);
    clearInterval(timer);
    timer = askId ? setInterval(() => (now.value = Date.now()), 100) : undefined;
  },
  { immediate: true },
);

onUnmounted(() => {
  clearInterval(timer);
  if (props.ask) asks.unmarkShown(props.ask.ask_id);
});

async function onStop(): Promise<void> {
  const { turnId, type, channel, dockScope } = readDomContext(rootRef.value);
  if (turnId == null) return;
  const turnHost = rootRef.value?.closest<HTMLElement>('[data-thread-id]') ?? null;
  const restoreText = turnHost ? lastUserText(turnHost) : '';
  const target = channel != null ? { channel, thread_id: turnId } : turnId;
  await session.requestStop(target, type, dockScope, restoreText);
}
</script>

<template>
  <ThinkingAndCalls
    class="activity"
    :work="work"
    :label="askLabel"
    :replies-late="repliesLate"
    :hide-thinking="hideThinking"
    :live-thinking="liveThinking"
    live
  >
    <span ref="rootRef" class="activity__controls">
      <span v-if="ask" class="activity__wait">· waiting for you · {{ waitedSeconds(ask.asked_at, now) }}s</span>
      <template v-if="ask?.kind === 'permission'">
        <span v-if="ask.data.summary" class="activity__ask">{{ actionLabel(ask.data.action_id) }}</span>
        <span class="activity__answers">
          <button
            type="button"
            class="activity__answer activity__answer--deny"
            @click="asks.reply(ask.ask_id, false)"
          >
            Deny
          </button>
          <button
            type="button"
            class="activity__answer activity__answer--allow"
            @click="asks.reply(ask.ask_id, true)"
          >
            Allow
          </button>
        </span>
      </template>
      <AskCodeEntry v-else-if="ask?.kind === 'code'" :ask="ask" />
      <button
        v-if="stopControl"
        class="activity__stop"
        :aria-label="undoable ? 'Stop and undo' : 'Stop subagent'"
        :title="undoable ? 'Stop & undo' : 'Stop subagent'"
        type="button"
        @click="onStop"
      >Stop</button>
    </span>
  </ThinkingAndCalls>
</template>
