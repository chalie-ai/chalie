<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { computed, ref } from 'vue';
import type { CatalogEntry, CatalogGroup, CatalogRegion } from '../../api/providers';

const props = defineProps<{ catalog: CatalogEntry[]; selectedId: string | null }>();

const emit = defineEmits<{ pick: [entry: CatalogEntry, region: CatalogRegion | null] }>();

const query = ref('');

const GROUPS: { id: CatalogGroup; label: string }[] = [
  { id: 'frontier', label: 'Frontier vendors' },
  { id: 'hosted', label: 'Hosted vendors' },
  { id: 'local', label: 'On your computer or your own server' },
  { id: 'other', label: 'Anything else' },
];

const customEntry = computed(() =>
  props.catalog.find((c) => c.platform === 'openai_compatible') ?? null,
);

interface PickerRow {
  entry: CatalogEntry;
  region: CatalogRegion | null;
}

function matchRow(entry: CatalogEntry, q: string): PickerRow | null {
  const region = entry.regions.find((r) => r.label.toLowerCase().includes(q));
  if (region) return { entry, region };
  const haystack = [entry.name, entry.description, ...entry.aliases]
    .join('\n')
    .toLowerCase();
  if (haystack.includes(q)) return { entry, region: null };
  return null;
}

const searching = computed(() => query.value.trim() !== '');

const flatRows = computed<PickerRow[]>(() => {
  const q = query.value.trim().toLowerCase();
  if (!searching.value) return props.catalog.map((entry) => ({ entry, region: null }));
  const rows: PickerRow[] = [];
  for (const entry of props.catalog) {
    const row = matchRow(entry, q);
    if (row) rows.push(row);
  }
  return rows;
});

const groups = computed(() => {
  if (searching.value) return [];
  return GROUPS.map((g) => ({
    ...g,
    rows: flatRows.value.filter((r) => r.entry.group === g.id),
  })).filter((g) => g.rows.length > 0);
});

function avatar(name: string): string {
  const s = (name || '').trim();
  return s ? s[0].toUpperCase() : '?';
}

function rowTitle(row: PickerRow): string {
  if (row.region) return `API key · ${row.region.label}`;
  return row.entry.description;
}

function pickCustom(): void {
  const entry = customEntry.value;
  if (entry) emit('pick', entry, null);
}
</script>

<template>
  <div class="pv-picker">
    <div class="pv-picker-search">
      <span class="pv-picker-search-icon">
        <Icon name="search" :size="16" />
      </span>
      <input
        v-model="query"
        type="text"
        placeholder="Search providers"
        aria-label="Search providers"
      />
      <button
        v-if="searching"
        type="button"
        class="pv-picker-clear"
        aria-label="Clear search"
        @click="query = ''"
      >
        <Icon name="x" :size="16" />
      </button>
    </div>

    <div class="pv-picker-list">
      <template v-if="searching">
        <template v-if="flatRows.length > 0">
          <button
            v-for="row in flatRows"
            :key="row.entry.id"
            type="button"
            :class="['pv-picker-row', { selected: row.entry.id === selectedId }]"
            @click="emit('pick', row.entry, row.region)"
          >
            <span class="pv-picker-avatar">{{ avatar(row.entry.name) }}</span>
            <span class="pv-picker-name">{{ row.entry.name }}</span>
            <span class="pv-picker-desc">
              <template v-if="row.region">
                API key · <mark>{{ row.region.label }}</mark>
              </template>
              <template v-else>{{ row.entry.description }}</template>
            </span>
            <Icon name="chevron-right" :size="16" class="pv-picker-chev" />
          </button>
        </template>
        <div v-else class="pv-picker-none">
          <p>No provider matches “{{ query.trim() }}”.</p>
          <p>Anything that speaks the OpenAI protocol works with a custom host.</p>
          <button v-if="customEntry" type="button" class="btn" @click="pickCustom">
            Use OpenAI-compatible (custom host)
          </button>
        </div>
      </template>

      <template v-else>
        <div v-for="g in groups" :key="g.id">
          <h4 class="pv-picker-group">{{ g.label }}</h4>
          <button
            v-for="row in g.rows"
            :key="row.entry.id"
            type="button"
            :class="['pv-picker-row', { selected: row.entry.id === selectedId }]"
            @click="emit('pick', row.entry, row.region)"
          >
            <span class="pv-picker-avatar">{{ avatar(row.entry.name) }}</span>
            <span class="pv-picker-name">{{ row.entry.name }}</span>
            <span class="pv-picker-desc">{{ rowTitle(row) }}</span>
            <Icon name="chevron-right" :size="16" class="pv-picker-chev" />
          </button>
        </div>
      </template>
    </div>
  </div>
</template>

<style scoped>
.pv-picker {
  border-radius: var(--radius-card);
  background: var(--surface);
}

.pv-picker-search {
  position: sticky;
  top: var(--topbar-h);
  z-index: 2;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 12px;
  background: var(--surface);
}

.pv-picker-search-icon {
  position: absolute;
  left: 24px;
  display: flex;
  align-items: center;
  color: var(--muted);
  pointer-events: none;
}

.pv-picker-search input {
  flex: 1;
  min-width: 0;
  padding-left: 32px;
  padding-right: 36px;
}

.pv-picker-clear {
  position: absolute;
  right: 16px;
  display: flex;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  border: 0;
  border-radius: var(--radius);
  background: transparent;
  color: var(--muted);
  cursor: pointer;
}

.pv-picker-clear:hover {
  background: var(--cell);
  color: var(--text);
}

.pv-picker-list {
  max-height: calc(100vh - 220px);
  min-height: 320px;
  overflow-y: auto;
  padding-bottom: 8px;
}

.pv-picker-group {
  margin: 0;
  padding: 12px 12px 4px;
  font-size: var(--fs-mono);
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--muted);
}

.pv-picker-row {
  display: grid;
  grid-template-columns: 28px minmax(0, 1fr) auto 16px;
  align-items: center;
  gap: 10px;
  width: 100%;
  min-height: 44px;
  padding: 4px 12px;
  border: 0;
  border-radius: 0;
  background: transparent;
  color: var(--text);
  font: inherit;
  text-align: left;
  cursor: pointer;
}

.pv-picker-row:hover {
  background: var(--cell);
}

.pv-picker-row.selected {
  background: var(--surface-2);
}

.pv-picker-row.selected .pv-picker-avatar {
  background: var(--pink);
  color: var(--on-pink);
}

.pv-picker-avatar {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  border-radius: var(--radius);
  background: var(--cell);
  color: var(--muted);
  font-size: var(--fs-body);
  font-weight: 700;
}

.pv-picker-name {
  min-width: 0;
  font-weight: 500;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.pv-picker-desc {
  max-width: 44vw;
  font-size: var(--fs-mono);
  color: var(--muted);
  text-align: right;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.pv-picker-desc mark {
  background: var(--cell);
  color: var(--text);
  border-radius: 3px;
  padding: 0 3px;
}

.pv-picker-chev {
  color: var(--muted);
}

.pv-picker-none {
  padding: 24px 16px;
  color: var(--muted);
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 8px;
}

.pv-picker-none p {
  margin: 0;
}

@media (max-width: 860px) {
  .pv-picker-list {
    max-height: none;
  }
}
</style>