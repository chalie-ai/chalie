<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { computed, ref, shallowRef, watch } from 'vue';
import { LoadingSkeleton } from '@chalie/shared';
import { conversation } from '../../api/conversation';
import { callsOpen, setCallsOpen, stepHead, summarizeCalls, visibleCalls, type StepWork } from '../../utils/turnSteps';
import ToolCallList from './ToolCallList.vue';

const props = defineProps<{
  work: StepWork;
  label?: string | null;
  live?: boolean;
  repliesLate?: boolean;
  hideThinking?: boolean;
  liveThinking?: string;
}>();

const expanded = ref(false);
const traces = shallowRef<string[] | null>(null);
const failed = ref(false);
const calls = computed(() => visibleCalls(props.work.tool_calls));
const summary = computed(() => summarizeCalls(calls.value, props.repliesLate, props.live));
const open = computed(() => callsOpen(calls.value));
const count = computed(() => props.work.thinking?.count ?? 0);
const showingLive = computed(() => Boolean(props.liveThinking) && !props.hideThinking);
const unfoldable = computed(() => (count.value > 0 && Boolean(props.work.id)) || Boolean(props.liveThinking));
const head = computed(() =>
  props.hideThinking && !props.liveThinking ? null : stepHead(props.label, props.live, unfoldable.value),
);
const headWord = computed(() => head.value?.word ?? '');
const headIcon = computed(() => head.value?.icon);
const headTitle = computed(() => head.value?.name || undefined);
const headName = computed(() => (head.value && !head.value.word ? head.value.name : undefined));

let newest = 0;
let readFor = '';

watch(showingLive, (on) => {
  expanded.value = on;
}, { immediate: true });

watch(() => props.work.id, () => {
  traces.value = null;
  failed.value = false;
  readFor = '';
});

watch([expanded, () => props.work.id, count], () => {
  if (props.liveThinking) return;
  if (!expanded.value || !unfoldable.value || !props.work.id) return;
  const id = props.work.id;
  const key = `${id}:${count.value}`;
  if (key === readFor && traces.value) return;
  const read = ++newest;
  failed.value = false;
  conversation.thinking(id).then(
    (next) => {
      if (read !== newest) return;
      traces.value = next;
      readFor = key;
    },
    (err: unknown) => {
      console.error(`Couldn't load thinking for ${id}`, err);
      if (read === newest) failed.value = true;
    },
  );
});
</script>

<template>
  <div v-if="head || calls.length || $slots.default" class="step">
    <div class="step__head">
      <button
        v-if="head"
        type="button"
        class="fold"
        :aria-expanded="unfoldable ? expanded : undefined"
        :disabled="!unfoldable"
        :title="headTitle"
        :aria-label="headName"
        @click="expanded = !expanded"
      >
        <span v-if="live" class="activity__mark" />
        <span class="step__phrase">
          <Icon v-if="headIcon" :name="headIcon" class="step__icon" :size="16" />
          <span v-if="headWord" class="step__label">{{ headWord }}</span>
        </span>
        <span v-if="unfoldable" class="fold-chev" aria-hidden="true">›</span>
      </button>
      <template v-if="calls.length">
        <span v-if="headWord" class="step__sep" aria-hidden="true">·</span>
        <button type="button" class="fold" :aria-expanded="open" @click="setCallsOpen(calls, !open)">
          <span class="step__phrase">
            <Icon name="square-terminal" class="step__icon" :size="16" />
            <span class="step__summary">{{ summary.text }}</span>
          </span>
          <template v-if="summary.failed">
            <span class="step__sep" aria-hidden="true">·</span>
            <span class="step__failed"><Icon name="x" :size="16" />{{ summary.failed }} failed</span>
          </template>
          <span class="fold-chev" aria-hidden="true">›</span>
        </button>
      </template>
      <slot />
    </div>
    <div
      v-if="unfoldable"
      class="trace-body"
      :class="{ 'trace-body--open': expanded }"
      :inert="!expanded"
    >
      <div v-if="expanded || traces" class="trace-body__inner">
        <pre v-if="liveThinking" class="step__trace">{{ liveThinking }}</pre>
        <template v-else>
          <p v-if="failed" class="call-detail__note call-detail__note--error">Couldn't load this thinking.</p>
          <LoadingSkeleton v-else-if="!traces" :rows="2" />
          <template v-else>
            <pre v-for="(trace, i) in traces" :key="i" class="step__trace">{{ trace }}</pre>
          </template>
        </template>
      </div>
    </div>
    <div v-if="calls.length" class="trace-body" :class="{ 'trace-body--open': open }" :inert="!open">
      <div class="trace-body__inner">
        <ToolCallList :calls="calls" :replies-late="repliesLate" />
      </div>
    </div>
  </div>
</template>
