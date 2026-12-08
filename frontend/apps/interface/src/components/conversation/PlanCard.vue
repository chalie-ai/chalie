<script setup lang="ts">
import { Icon } from '@chalie/shared';
import type { IconName } from '@chalie/shared';
import type { PlanTask } from '../../api/conversation';

defineProps<{ tasks: PlanTask[] }>();

const STATUS_TEXT: Record<PlanTask['status'], string> = {
  todo: 'to do',
  in_progress: 'in progress',
  done: 'done',
  cancelled: 'cancelled',
};

const MARK: Record<PlanTask['status'], IconName> = {
  todo: 'circle-dashed',
  in_progress: 'loader-circle',
  done: 'circle-check',
  cancelled: 'circle-slash',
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
        <Icon :name="MARK[t.status]" :size="13" :class="{ 'plan-task__spin': t.status === 'in_progress' }" />
      </span>
      <span class="plan-task__title">{{ t.title }}</span>
      <span class="plan-task__status">, {{ STATUS_TEXT[t.status] }}</span>
    </li>
  </ol>
</template>

<style scoped lang="scss">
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

.plan-task__spin {
  animation: plan-spin 1s linear infinite;
}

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
