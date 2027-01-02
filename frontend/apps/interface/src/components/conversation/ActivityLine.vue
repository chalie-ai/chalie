<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from 'vue';
import type { LiveToolPill } from '../../utils/liveActTrail';
import { criticChecking, type StepCall, type StepWork } from '../../utils/turnSteps';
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
    ask?: InlineAsk | null;
    repliesLate?: boolean;
  }>(),
  { pills: () => [], work: null, ask: null, repliesLate: false },
);

const asks = useAsksStore();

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

const label = computed(() =>
  askLabel.value ?? (criticChecking(work.value.tool_calls) ? 'The critic is checking the work' : null),
);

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
</script>

<template>
  <ThinkingAndCalls
    class="activity"
    :work="work"
    :label="label"
    :replies-late="repliesLate"
    live
  >
    <span v-if="ask" class="activity__controls">
      <span class="activity__wait">· waiting for you · {{ waitedSeconds(ask.asked_at, now) }}s</span>
      <template v-if="ask.kind === 'permission'">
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
      <AskCodeEntry v-else-if="ask.kind === 'code'" :ask="ask" />
    </span>
  </ThinkingAndCalls>
</template>
