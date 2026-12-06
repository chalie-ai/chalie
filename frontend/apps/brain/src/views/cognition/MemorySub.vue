<script setup lang="ts">
import { nextTick, onMounted, ref } from 'vue';
import { cognition, type MemoryPointer, type MemoryRecord } from '../../api/cognition';
import { LoadingSkeleton } from '@chalie/shared';
import EmptyState from '../../ui/EmptyState.vue';

const search = ref('');
const query = ref('');
const records = ref<MemoryRecord[]>([]);
const hasMore = ref(false);
const loading = ref(true);
const loadFailed = ref(false);
const highlighted = ref<number | null>(null);
const notice = ref('');
let generation = 0;

async function fetchPage(fresh: boolean): Promise<void> {
  const gen = ++generation;
  if (fresh) records.value = [];
  loading.value = true;
  loadFailed.value = false;
  try {
    const page = await cognition.memory({
      offset: records.value.length,
      q: query.value || undefined,
    });
    if (gen !== generation) return;
    const shown = new Set(records.value.map((r) => r.id));
    records.value = [...records.value, ...page.rows.filter((r) => !shown.has(r.id))];
    hasMore.value = page.has_more;
  } catch (e) {
    if (gen !== generation) return;
    console.warn('[memory] records fetch failed:', e);
    loadFailed.value = true;
  } finally {
    if (gen === generation) loading.value = false;
  }
}

function submitSearch(): void {
  query.value = search.value.trim();
  highlighted.value = null;
  notice.value = '';
  void fetchPage(true);
}

function loadMore(): void {
  void fetchPage(false);
}

async function followLink(pointer: MemoryPointer): Promise<void> {
  highlighted.value = null;
  notice.value = '';
  if (query.value !== '') {
    search.value = '';
    query.value = '';
    await fetchPage(true);
  }
  while (!records.value.some((r) => r.id === pointer.id) && hasMore.value && !loadFailed.value) {
    await fetchPage(false);
  }
  await nextTick();
  const target = document.getElementById(`memory-${pointer.id}`);
  if (!target) {
    if (!loadFailed.value) notice.value = `Memory #${pointer.id} is no longer in the index.`;
    return;
  }
  target.scrollIntoView({ behavior: 'smooth', block: 'center' });
  highlighted.value = pointer.id;
}

onMounted(() => void fetchPage(true));
</script>

<template>
  <div class="records-controls">
    <input
      v-model="search"
      type="text"
      class="search-input"
      placeholder="Search…"
      aria-label="Search…"
      @keydown.enter="submitSearch"
    />
  </div>
  <EmptyState v-if="notice" :message="notice" />
  <LoadingSkeleton v-if="loading && records.length === 0" class="loading" :rows="4" />
  <EmptyState v-else-if="loadFailed && records.length === 0" message="Failed to load data." />
  <EmptyState v-else-if="records.length === 0" message="No records found." />
  <template v-else>
    <table class="records-table">
      <thead>
        <tr>
          <th>Id</th>
          <th>Date</th>
          <th>Line</th>
          <th>Body</th>
          <th>Links</th>
        </tr>
      </thead>
      <tbody>
        <tr
          v-for="r in records"
          :id="`memory-${r.id}`"
          :key="r.id"
          :style="r.id === highlighted ? { background: 'var(--cell)' } : undefined"
        >
          <td class="key-cell">#{{ r.id }}</td>
          <td>{{ r.happened_on }}</td>
          <td class="key-cell">
            <div>{{ r.line }}</div>
            <div v-if="r.keywords.length > 0" class="memory-keywords">
              <span v-for="k in r.keywords" :key="k" class="tag">{{ k }}</span>
            </div>
          </td>
          <td>{{ r.body }}</td>
          <td>
            <div v-if="r.links_out.length > 0" class="memory-links">
              <div class="lbl">Links to</div>
              <a
                v-for="p in r.links_out"
                :key="`to-${p.id}`"
                :href="`#memory-${p.id}`"
                @click.prevent="followLink(p)"
                >#{{ p.id }} {{ p.line }}</a
              >
            </div>
            <div v-if="r.linked_from.length > 0" class="memory-links">
              <div class="lbl">Linked from</div>
              <a
                v-for="p in r.linked_from"
                :key="`from-${p.id}`"
                :href="`#memory-${p.id}`"
                @click.prevent="followLink(p)"
                >#{{ p.id }} {{ p.line }}</a
              >
            </div>
            <span v-if="r.links_out.length === 0 && r.linked_from.length === 0">—</span>
          </td>
        </tr>
      </tbody>
    </table>
    <div v-if="hasMore || loadFailed" class="records-footer">
      <EmptyState v-if="loadFailed" message="Failed to load more." />
      <button class="btn" :disabled="loading" @click="loadMore">Load more</button>
    </div>
  </template>
</template>

<style scoped>
.memory-keywords {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-xs);
  margin-top: var(--space-xs);
}

.memory-links {
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin-bottom: var(--space-sm);
}
</style>
