<script setup lang="ts">
import { Icon } from '@chalie/shared';
import type { IconName } from '@chalie/shared';
import { useId } from 'vue';
import { callKind } from '../../utils/toolCatalog';
import { detailOpen, toggleDetail } from '../../utils/toolCallDetails';
import { callLabel, callMark, type StepCall } from '../../utils/turnSteps';
import ToolCallDetail from './ToolCallDetail.vue';

const props = defineProps<{
  calls: StepCall[];
  repliesLate?: boolean;
}>();

const STATUS: Record<StepCall['state'], { icon: IconName; label: string }> = {
  done: { icon: 'check', label: 'succeeded' },
  error: { icon: 'x', label: 'failed' },
  started: { icon: 'minus', label: 'running' },
};

const listId = useId();
const detailId = (c: StepCall): string => `${listId}-call-${c.id}`;
const mark = (c: StepCall): StepCall['state'] => callMark(c, props.repliesLate);
</script>

<template>
  <div class="calls">
    <template v-for="c in calls" :key="c.id">
      <button
        type="button"
        class="call"
        :class="`call--${mark(c)}`"
        :aria-expanded="detailOpen(c.id)"
        :aria-controls="detailId(c)"
        @click="toggleDetail(c.id)"
      >
        <Icon :name="callKind(c).icon" class="call__icon" :size="16" />
        <span class="call__summary">{{ callLabel(c) }}</span>
        <Icon
          :name="STATUS[mark(c)].icon"
          class="call__mark"
          :size="16"
          role="img"
          aria-hidden="false"
          :aria-label="STATUS[mark(c)].label"
        />
      </button>
      <ToolCallDetail v-if="detailOpen(c.id)" :id="detailId(c)" :call="c" />
    </template>
  </div>
</template>
