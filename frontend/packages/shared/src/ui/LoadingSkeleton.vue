<script setup lang="ts">
/**
 * Stands in for content that is still on its way: flat bars, drawn in the
 * empty-slot colour, where the rows will land. Nothing moves; the real content
 * replaces the bars as soon as it arrives. A screen reader hears `label`.
 */
withDefaults(defineProps<{ rows?: number; label?: string }>(), { rows: 3, label: 'Loading' });
</script>

<template>
  <div class="loading-skeleton" role="status" aria-busy="true" :aria-label="label">
    <span v-for="row in rows" :key="row" class="loading-skeleton__bar" />
  </div>
</template>

<style scoped>
.loading-skeleton {
  display: flex;
  flex-direction: column;
  gap: 10px;
  width: 100%;
}
.loading-skeleton__bar {
  display: block;
  height: 12px;
  background: var(--cell);
}
.loading-skeleton__bar:nth-child(3n + 2) {
  width: 84%;
}
.loading-skeleton__bar:nth-child(3n) {
  width: 62%;
}
</style>
