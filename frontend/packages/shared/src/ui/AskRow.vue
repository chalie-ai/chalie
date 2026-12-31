<script setup lang="ts">
import { computed } from 'vue';
import { useAsksStore, type RowAsk } from '../stores/asks';
import { actionLabel, CODE_ASK_WORDS, originLabel, waitedSeconds } from '../utils/askLabels';
import AskCodeEntry from './AskCodeEntry.vue';

const props = defineProps<{
  ask: RowAsk;
  now: number;
}>();

const emit = defineEmits<{ open: [] }>();

const asks = useAsksStore();

const label = computed(() => {
  if (props.ask.kind === 'permission') return props.ask.data.summary || actionLabel(props.ask.data.action_id);
  if (props.ask.kind === 'code') return CODE_ASK_WORDS[props.ask.data.service].heading;
  return props.ask.data.reason || 'Chalie needs you in the browser';
});
</script>

<template>
  <div class="activity activity--docked">
    <span class="activity__lead">
      <span class="activity__mark" />
      <span v-if="ask.data.origin" class="activity__origin">{{ originLabel(ask.data.origin) }} · #{{ ask.data.origin.thread_id }} ·</span>
      <span class="activity__label">{{ label }}</span>
    </span>
    <span class="activity__controls">
      <span class="activity__wait">waiting for you · {{ waitedSeconds(ask.asked_at, now) }}s</span>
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
      <span v-else-if="ask.kind === 'handoff'" class="activity__ask">Browser</span>
      <button v-if="ask.kind === 'handoff'" type="button" class="activity__stop" @click="emit('open')">Open</button>
    </span>
  </div>
</template>

<style>

.activity__mark {
  flex-shrink: 0;
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--pink);
  animation: working 1.4s ease-in-out infinite;
}

.activity__label {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--text);
}

.activity__lead,
.activity__controls {
  display: inline-flex;
  align-items: center;
  gap: var(--space-sm);
  min-width: 0;
}

.activity__controls {
  flex-wrap: wrap;
  row-gap: var(--space-xs);
}

.activity__mark,
.activity__origin,
.activity__wait,
.activity__controls > button {
  flex-shrink: 0;
  white-space: nowrap;
}

.activity__stop {
  display: inline-flex;
  align-items: center;
  height: var(--control-h);
  margin-inline-start: var(--space-sm);
  padding: 0 var(--space-sm);
  border-radius: var(--radius);
  background: none;
  font: 500 var(--fs-body)/1 var(--font-ui);
  color: var(--muted);
}

.activity__stop:hover {
  background: var(--surface-2);
  color: var(--text);
}

.activity__wait,
.activity__ask {
  overflow: hidden;
  text-overflow: ellipsis;
  font-family: var(--font-ui);
  font-size: var(--fs-mono);
  font-variant-numeric: tabular-nums;
  color: var(--muted);
  white-space: nowrap;
}

.activity__ask::before {
  content: '· ';
}

.activity__answers {
  display: inline-flex;
  gap: var(--space-xs);
  flex-shrink: 0;
}

.activity__answer {
  height: var(--control-h);
  padding: 0 var(--space-md);
  border-radius: var(--radius);
  font: 600 var(--fs-body)/1 var(--font-ui);
  cursor: pointer;
}

.activity__answer:active:not(:disabled) {
  translate: 0 1px;
}

.activity__answer:disabled {
  opacity: 0.45;
}

.activity__answer--allow {
  background: var(--brand);
  color: var(--on-brand);
}

.activity__answer--allow:hover:not(:disabled) {
  filter: brightness(1.1);
}

.activity__answer--deny {
  background: var(--surface-2);
  color: var(--text);
}

.activity__answer--deny:hover {
  background: var(--cell);
}

.activity--docked {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  column-gap: var(--space-sm);
  row-gap: var(--space-xs);
  min-width: 0;
  padding: var(--space-xs) var(--space-xs) var(--space-xs) var(--space-md);
  border-radius: var(--radius-card);
  background: var(--surface-2);
}

.activity--docked .activity__answer--deny,
.activity--docked .activity__stop:hover {
  background: var(--cell);
}

.activity--docked .activity__answer--deny:hover {
  background: color-mix(in srgb, var(--cell), var(--text) 10%);
}

.activity--docked .activity__label {
  font: 400 var(--fs-body)/1.55 var(--font-ui);
  color: var(--text);
  white-space: normal;
}

.activity--docked .activity__origin {
  flex-shrink: 1;
  min-width: 0;
  overflow-wrap: anywhere;
  white-space: normal;
}

@media (min-width: 641px) {
  .activity--docked .activity__controls {
    margin-inline-start: auto;
  }
}
</style>
