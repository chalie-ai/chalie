<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { Search } from '@lucide/vue';
import { useArtifactsStore } from '../../stores/artifacts';
import SideDrawer from './SideDrawer.vue';

const artifacts = useArtifactsStore();
const query = ref('');

const rows = computed(() => {
  const needle = query.value.trim().toLowerCase();
  if (!needle) return artifacts.items;
  return artifacts.items.filter((item) => item.name.toLowerCase().includes(needle));
});

watch(
  () => artifacts.drawerOpen,
  (open) => {
    if (open) void artifacts.load();
  },
);
</script>

<template>
  <SideDrawer :open="artifacts.drawerOpen" title="Artifacts" @close="artifacts.closeDrawer()">
    <div class="artifacts-drawer__search">
      <div class="artifacts-drawer__field">
        <Search :size="16" aria-hidden="true" />
        <input
          v-model="query"
          class="artifacts-drawer__input"
          autocomplete="off"
          spellcheck="false"
          placeholder="Search by name"
          aria-label="Search artifacts by name"
        />
      </div>
    </div>

    <p v-if="!artifacts.items.length" class="drawer-empty">No artifacts yet</p>
    <p v-else-if="!rows.length" class="drawer-empty">No artifact matches your search</p>

    <button
      v-for="item in rows"
      :key="item.name"
      type="button"
      class="drawer-row"
      @click="artifacts.openPreview(item.name)"
    >
      <span class="drawer-row__top">
        <span class="drawer-row__label">{{ item.name }}</span>
      </span>
      <span class="drawer-row__sub">{{ item.modified }}</span>
    </button>
  </SideDrawer>
</template>

<style scoped lang="scss">
.artifacts-drawer__search {
  position: sticky;
  top: 0;
  z-index: 1;
  padding: var(--space-xs) var(--space-md) var(--space-sm);
  background: var(--surface);
}

.artifacts-drawer__field {
  display: flex;
  align-items: center;
  gap: var(--space-sm);
  height: var(--control-h);
  padding: 0 var(--space-sm);
  background: var(--surface-2);
  color: var(--muted);
  border-radius: var(--radius);
}

.artifacts-drawer__input {
  flex: 1;
  min-width: 0;
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--text);
  font: 400 var(--fs-body) var(--font-ui);
}

.artifacts-drawer__input::placeholder {
  color: var(--muted);
}
</style>
