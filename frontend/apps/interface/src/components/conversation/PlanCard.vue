<!-- The plan the agent keeps while it works one message: its tasks in order on
     a rounded card with a soft neon ground, each with a mark that moves with
     the task — a dashed circle to do, a spinning arc in progress, a
     check-circle drawn in when done, a slashed circle (the title struck
     through) when cancelled. It stands under the message it plans while that
     message is worked, and scrolls with its turn; a settled message shows no
     plan. -->
<script setup lang="ts">
import { CircleDashed } from '@lucide/vue';
import type { PlanTask } from '../../api/conversation';

defineProps<{ tasks: PlanTask[] }>();

// The mark is decoration; the status is read out with the title.
const STATUS_TEXT: Record<PlanTask['status'], string> = {
  todo: 'to do',
  in_progress: 'in progress',
  done: 'done',
  cancelled: 'cancelled',
};
</script>

<template>
  <ol class="plan-card" aria-label="Plan">
    <li
      v-for="t in tasks"
      :key="t.number"
      class="plan-task"
      :class="`plan-task--${t.status}`"
    >
      <span class="plan-task__mark" aria-hidden="true">
        <CircleDashed v-if="t.status === 'todo'" :size="13" />
        <svg
          v-else
          width="13"
          height="13"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="2"
          stroke-linecap="round"
          stroke-linejoin="round"
        >
          <template v-if="t.status === 'in_progress'">
            <circle class="plan-task__track" cx="12" cy="12" r="10" />
            <path class="plan-task__spin" d="M22 12a10 10 0 0 0-10-10" />
          </template>
          <template v-else>
            <circle cx="12" cy="12" r="10" />
            <path :d="t.status === 'done' ? 'm8 12 3 3 5-6' : 'M8 16 16 8'" />
          </template>
        </svg>
      </span>
      <span class="plan-task__title">{{ t.title }}</span>
      <span class="plan-task__status">, {{ STATUS_TEXT[t.status] }}</span>
    </li>
  </ol>
</template>

<style scoped lang="scss">
// Soft neon ground.
.plan-card {
  width: 100%;
  margin: 0;
  padding: 5px 10px;
  border-radius: var(--radius-card);
  list-style: none;
  background: linear-gradient(
    135deg,
    color-mix(in srgb, var(--pink) 6%, var(--bg)),
    color-mix(in srgb, var(--violet) 6%, var(--bg))
  );
}

.plan-task {
  display: flex;
  align-items: center;
  gap: 6px;
  min-height: 21px;
  font-size: var(--fs-mono);
  color: var(--text);
}

.plan-task--in_progress {
  font-weight: 500;
}

.plan-task--done,
.plan-task--cancelled {
  color: var(--muted);
}

.plan-task--cancelled .plan-task__title {
  text-decoration: line-through;
}

.plan-task__mark {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 13px;
  height: 13px;
  flex-shrink: 0;
}

.plan-task--todo .plan-task__mark,
.plan-task--cancelled .plan-task__mark {
  color: var(--muted);
}

.plan-task--in_progress .plan-task__mark {
  color: var(--pink-text);
}

.plan-task--done .plan-task__mark {
  color: var(--allow-text);
}

.plan-task__track {
  opacity: 0.22;
}

.plan-task__spin {
  transform-origin: 12px 12px;
  animation: plan-spin 1s linear infinite;
}

// Read by screen readers only — the mark carries it visually.
.plan-task__status {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip-path: inset(50%);
  white-space: nowrap;
}

@keyframes plan-spin {
  to { transform: rotate(360deg); }
}
</style>
