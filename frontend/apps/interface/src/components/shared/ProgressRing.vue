<script setup lang="ts">
withDefaults(defineProps<{ percent: number; color?: string }>(), { color: undefined });
</script>

<template>
  <svg class="context-ring__dial" viewBox="0 0 36 36" aria-hidden="true">
    <circle class="context-ring__track" cx="18" cy="18" r="14" />
    <circle
      class="context-ring__fill"
      cx="18"
      cy="18"
      r="14"
      pathLength="100"
      stroke-dasharray="100"
      :stroke-dashoffset="100 - percent"
      :style="color ? { stroke: color } : undefined"
    />
  </svg>
</template>
