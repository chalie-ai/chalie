<script setup lang="ts">
import { computed } from 'vue';
import type { Tool } from '../../api/cognition';
import { cognition } from '../../api/cognition';
import { capitalize } from '../../utils/format';
import { useAsyncResource, LoadingSkeleton } from '@chalie/shared';
import EmptyState from '../../ui/EmptyState.vue';

const {
  data: tools,
  loading,
  error: loadFailed,
} = useAsyncResource(async () => (await cognition.tools()).tools ?? [], { initial: [] as Tool[] });

interface ToolRow {
  name: string;
  count: number;
  share: number;
}

function toolLabel(raw: string): string {
  const words = raw.replace(/[_-]+/g, ' ').trim();
  return words === '' ? '' : capitalize(words);
}

const rows = computed<ToolRow[]>(() => {
  const listed = tools.value.map((t) => ({
    name: toolLabel(t.tool_name || ''),
    count: t.count ?? 0,
  }));
  const peak = Math.max(...listed.map((r) => r.count), 1);
  return listed
    .map((r) => ({ name: r.name, count: r.count, share: (r.count / peak) * 100 }))
    .sort((a, b) => b.count - a.count);
});
</script>

<template>
  <template v-if="loading"><LoadingSkeleton class="loading" :rows="4" /></template>
  <template v-else-if="loadFailed"><EmptyState message="Failed to load data." /></template>
  <template v-else>
    <EmptyState v-if="tools.length === 0" message="No tools loaded." />
    <ul v-else class="tool-rows">
      <li
        v-for="(r, i) in rows"
        :key="`${r.name}-${i}`"
        class="tool-row"
        :style="{ '--fill': `${r.share}%` }"
      >
        <span class="tool-name">{{ r.name }}</span>
        <span class="tool-count">{{ r.count.toLocaleString() }}</span>
      </li>
    </ul>
  </template>
</template>

<style scoped>
.tool-rows {
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.tool-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-sm);
  height: 40px;
  padding: 0 var(--space-md);
  border-radius: var(--radius);
  background-image: linear-gradient(
    to right,
    color-mix(in srgb, var(--pink) 22%, transparent) var(--fill, 0%),
    transparent var(--fill, 0%)
  );
}

.tool-name {
  min-width: 0;
  color: var(--text);
  font-size: var(--fs-body);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.tool-count {
  flex-shrink: 0;
  color: var(--muted);
  text-align: right;
  font-variant-numeric: tabular-nums;
}
</style>
