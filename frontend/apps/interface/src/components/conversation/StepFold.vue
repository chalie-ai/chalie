<script setup lang="ts">
import { Icon } from '@chalie/shared';
import type { StepHead } from '../../utils/turnSteps';

defineProps<{
  head: StepHead | null;
  live?: boolean;
  expandable: boolean;
  expanded: boolean;
}>();

const emit = defineEmits<{ toggle: [] }>();
</script>

<template>
  <div class="step">
    <div class="step__head">
      <button
        v-if="head"
        type="button"
        class="fold"
        :aria-expanded="expandable ? expanded : undefined"
        :disabled="!expandable"
        :title="head.name || undefined"
        :aria-label="head.word ? undefined : head.name"
        @click="emit('toggle')"
      >
        <span v-if="live" class="activity__mark" />
        <span class="step__phrase">
          <Icon v-if="head.icon" :name="head.icon" class="step__icon" :size="16" />
          <span v-if="head.word" class="step__label">{{ head.word }}</span>
        </span>
        <span v-if="expandable" class="fold-chev" aria-hidden="true">›</span>
      </button>
      <slot name="head" />
    </div>
    <div
      v-if="expandable"
      class="trace-body"
      :class="{ 'trace-body--open': expanded }"
      :inert="!expanded"
    >
      <slot name="body" />
    </div>
    <slot />
  </div>
</template>
