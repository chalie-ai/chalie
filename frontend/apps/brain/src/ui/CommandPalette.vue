<script setup lang="ts">
import { Icon } from '@chalie/shared';
import type { IconName } from '@chalie/shared';
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useRouter } from 'vue-router';
import { useShellStore } from '../stores/shell';

const shell = useShellStore();
const router = useRouter();

const query = ref('');
const selectedIdx = ref(0);
const inputRef = ref<HTMLInputElement | null>(null);

interface CPItem {
  kind: string;
  label: string;
  icon: IconName;
  path: string;
}

const ALL_ITEMS: CPItem[] = [
  { kind: 'Jump', label: 'Providers', icon: 'layout-grid', path: '/providers' },
  { kind: 'Jump', label: 'Cognition · Memory', icon: 'history', path: '/cognition/memory' },
  { kind: 'Jump', label: 'Cognition · Tools', icon: 'wrench', path: '/cognition/tools' },
  { kind: 'Jump', label: 'Cognition · World state', icon: 'globe', path: '/cognition/world' },
  {
    kind: 'Jump',
    label: 'Cognition · Personality',
    icon: 'sparkles',
    path: '/cognition/personality',
  },
  { kind: 'Jump', label: 'Cognition · Errors', icon: 'triangle-alert', path: '/cognition/errors' },
  { kind: 'Jump', label: 'Cognition · Usage', icon: 'chart-line', path: '/cognition/usage' },
  { kind: 'Jump', label: 'Scheduler', icon: 'calendar', path: '/scheduler' },
  { kind: 'Jump', label: 'Lists', icon: 'list', path: '/lists' },
  { kind: 'Jump', label: 'Capabilities', icon: 'settings', path: '/capabilities' },
  { kind: 'Jump', label: 'Policies · Chat', icon: 'shield-check', path: '/policies/chat' },
  { kind: 'Jump', label: 'Policies · Background', icon: 'shield-check', path: '/policies/background' },
  {
    kind: 'Jump',
    label: 'Policies · External agent',
    icon: 'shield-check',
    path: '/policies/external',
  },
  { kind: 'Jump', label: 'MCP', icon: 'server', path: '/mcp' },
  { kind: 'Jump', label: 'Import / Export', icon: 'database-backup', path: '/import-export' },
];

const filtered = computed(() => {
  const q = query.value.toLowerCase();
  return q ? ALL_ITEMS.filter((i) => i.label.toLowerCase().includes(q)) : ALL_ITEMS;
});

watch(query, () => {
  selectedIdx.value = 0;
});
watch(
  () => shell.commandPaletteOpen,
  (v) => {
    if (v) {
      query.value = '';
      selectedIdx.value = 0;
      void nextTick(() => inputRef.value?.focus());
    }
  },
);

function selectItem(item: CPItem): void {
  if (shell.providersOnly && item.path !== '/providers') return;
  void router.push(item.path);
  shell.closeCommandPalette();
}

function onKeydown(e: KeyboardEvent): void {
  if (e.key === 'ArrowDown') {
    e.preventDefault();
    selectedIdx.value = Math.min(filtered.value.length - 1, selectedIdx.value + 1);
  } else if (e.key === 'ArrowUp') {
    e.preventDefault();
    selectedIdx.value = Math.max(0, selectedIdx.value - 1);
  } else if (e.key === 'Enter') {
    e.preventDefault();
    const item = filtered.value[selectedIdx.value];
    if (item) selectItem(item);
  } else if (e.key === 'Escape') {
    e.preventDefault();
    shell.closeCommandPalette();
  }
}

function onGlobalKeydown(e: KeyboardEvent): void {
  if ((e.metaKey || e.ctrlKey) && e.key === 'k') {
    e.preventDefault();
    shell.toggleCommandPalette();
  } else if (e.key === 'Escape' && shell.commandPaletteOpen) {
    e.preventDefault();
    shell.closeCommandPalette();
  }
}

onMounted(() => document.addEventListener('keydown', onGlobalKeydown));
onBeforeUnmount(() => document.removeEventListener('keydown', onGlobalKeydown));
</script>

<template>
  <div
    :class="['cp-overlay', { hidden: !shell.commandPaletteOpen }]"
    @click.self="shell.closeCommandPalette()"
  >
    <div v-if="shell.commandPaletteOpen" class="cp">
      <input
        ref="inputRef"
        v-model="query"
        class="cp-input"
        aria-label="Search the brain"
        placeholder="Search the brain… (try 'memory', 'policy')"
        @keydown="onKeydown"
      />
      <div class="cp-results">
        <template v-if="filtered.length > 0">
          <div class="cp-section">Jump</div>
          <div
            v-for="(item, idx) in filtered"
            :key="item.path"
            :class="['cp-row', { selected: idx === selectedIdx }]"
            :data-section="item.path.split('/')[1]"
            :data-sub="item.path.split('/')[2] || ''"
            @click="selectItem(item)"
          >
            <span class="cp-icon"><Icon :name="item.icon" :size="16" /></span>
            <span>{{ item.label }}</span>
            <span v-if="idx === selectedIdx" class="cp-hint">↵</span>
          </div>
        </template>
        <div v-else class="cp-empty">No matches. Try fewer words.</div>
      </div>
      <div class="cp-footer">
        <span><kbd>↑</kbd><kbd>↓</kbd> navigate · <kbd>↵</kbd> open · <kbd>esc</kbd> close</span>
        <span>{{ filtered.length }} result{{ filtered.length === 1 ? '' : 's' }}</span>
      </div>
    </div>
  </div>
</template>
