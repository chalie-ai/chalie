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
const openIds = ref(new Set<number>());
let generation = 0;

function shortDate(raw: string): string {
  const stamp = /^(\d{4})-(\d{2})-(\d{2})/.exec(raw);
  if (!stamp) return raw;
  const day = new Date(Number(stamp[1]), Number(stamp[2]) - 1, Number(stamp[3]));
  const thisYear = day.getFullYear() === new Date().getFullYear();
  return day.toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: thisYear ? undefined : 'numeric' });
}

function isOpen(id: number): boolean {
  return openIds.value.has(id);
}

function toggleCard(id: number): void {
  const next = new Set(openIds.value);
  if (next.has(id)) {
    next.delete(id);
  } else {
    next.add(id);
  }
  openIds.value = next;
}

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
  if (!isOpen(pointer.id)) toggleCard(pointer.id);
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
    <div class="memory-cards">
      <div
        v-for="r in records"
        :id="`memory-${r.id}`"
        :key="r.id"
        class="memory-card"
        :class="{ 'is-highlighted': r.id === highlighted }"
        role="button"
        tabindex="0"
        :aria-expanded="isOpen(r.id)"
        @click="toggleCard(r.id)"
        @keydown.enter.self.prevent="toggleCard(r.id)"
        @keydown.space.self.prevent="toggleCard(r.id)"
      >
        <div class="memory-card-head">
          <span class="memory-line">{{ r.line }}</span>
          <span class="memory-date">{{ shortDate(r.happened_on) }}</span>
        </div>
        <p class="memory-body" :class="{ 'is-clamped': !isOpen(r.id) }">{{ r.body }}</p>
        <div v-if="isOpen(r.id)" class="memory-detail">
          <div class="memory-meta">
            <span class="lbl">Id</span>
            <span class="memory-value">#{{ r.id }}</span>
          </div>
          <div v-if="r.links_out.length > 0" class="memory-meta">
            <span class="lbl">Links to</span>
            <a
              v-for="p in r.links_out"
              :key="`to-${p.id}`"
              :href="`#memory-${p.id}`"
              @click.prevent.stop="followLink(p)"
              >#{{ p.id }} {{ p.line }}</a
            >
          </div>
          <div v-if="r.linked_from.length > 0" class="memory-meta">
            <span class="lbl">Linked from</span>
            <a
              v-for="p in r.linked_from"
              :key="`from-${p.id}`"
              :href="`#memory-${p.id}`"
              @click.prevent.stop="followLink(p)"
              >#{{ p.id }} {{ p.line }}</a
            >
          </div>
          <div v-if="r.keywords.length > 0" class="memory-meta">
            <span class="lbl">Keywords</span>
            <span class="memory-value">{{ r.keywords.join(', ') }}</span>
          </div>
        </div>
      </div>
    </div>
    <div v-if="hasMore || loadFailed" class="records-footer">
      <EmptyState v-if="loadFailed" message="Failed to load more." />
      <button class="btn" :disabled="loading" @click="loadMore">Load more</button>
    </div>
  </template>
</template>

<style scoped>
.memory-cards {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.memory-card {
  min-width: 0;
  padding: var(--space-md);
  border-radius: var(--radius-card);
  background: var(--surface);
  cursor: pointer;
}

.memory-card.is-highlighted {
  background: var(--cell);
}

.memory-card-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: var(--space-sm);
}

.memory-line {
  min-width: 0;
  color: var(--text);
  font-size: var(--fs-body);
  font-weight: 600;
  overflow-wrap: anywhere;
}

.memory-date {
  flex-shrink: 0;
  color: var(--muted);
  font-family: var(--font-ui);
  font-size: var(--fs-mono);
}

.memory-body {
  margin: var(--space-xs) 0 0;
  color: var(--muted);
  font-size: var(--fs-body);
  overflow-wrap: anywhere;
}

.memory-body.is-clamped {
  display: -webkit-box;
  -webkit-line-clamp: 2;
  line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}

.memory-detail {
  display: flex;
  flex-direction: column;
  gap: var(--space-sm);
  margin-top: var(--space-sm);
}

.memory-meta {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.memory-value {
  color: var(--text);
  font-size: var(--fs-body);
  overflow-wrap: anywhere;
}

.memory-meta a {
  overflow-wrap: anywhere;
}
</style>
