<script setup lang="ts">
import { Icon, LoadingSkeleton } from '@chalie/shared';
import type { StepHead } from '../../utils/turnSteps';

defineProps<{
  head: StepHead | null;
  live?: boolean;
  expandable: boolean;
  expanded: boolean;
  failed: boolean;
  loaded: boolean;
  failNote: string;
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
      <div v-if="expanded || loaded" class="trace-body__inner">
        <p v-if="failed" class="call-detail__note call-detail__note--error">{{ failNote }}</p>
        <LoadingSkeleton v-else-if="!loaded" :rows="2" />
        <slot v-else name="body" />
      </div>
    </div>
    <slot />
  </div>
</template>
