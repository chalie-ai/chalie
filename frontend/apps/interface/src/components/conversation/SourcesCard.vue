<script setup lang="ts">
import { computed, ref } from 'vue';

const CLOSED_ROWS = 4;

const props = defineProps<{
  pages: string[];
}>();

const expanded = ref(false);

const domains = computed(() => {
  const firstPage = new Map<string, string>();
  for (const url of props.pages) {
    const domain = new URL(url).hostname.replace(/^www\./, '');
    if (!firstPage.has(domain)) firstPage.set(domain, url);
  }
  return [...firstPage].slice(0, CLOSED_ROWS).map(([text, url]) => ({ text, url }));
});

const links = computed(() =>
  expanded.value ? props.pages.map((url) => ({ text: url, url })) : domains.value,
);

const hasMore = computed(() => props.pages.length > domains.value.length);
</script>

<template>
  <div class="rich-card sources-card">
    <div class="sources-card__title">Sources</div>
    <ul class="sources-card__list">
      <li v-for="link in links" :key="link.url">
        <a class="sources-card__link" :href="link.url" target="_blank" rel="noopener noreferrer">{{ link.text }}</a>
      </li>
    </ul>
    <button
      v-if="hasMore"
      type="button"
      class="btn sources-card__toggle"
      :aria-expanded="expanded"
      @click="expanded = !expanded"
    >
      {{ expanded ? 'See less' : 'See more' }}
    </button>
  </div>
</template>

<style scoped lang="scss">
.rich-card.sources-card {
  width: 100%;
  border-radius: var(--radius-card);
  background: var(--surface-2);
}

.sources-card__title {
  margin-bottom: var(--space-sm);
  font-size: var(--fs-body);
  font-weight: 600;
  color: var(--text);
}

.sources-card__list {
  margin: 0;
  padding: 0;
  list-style: none;
}

.sources-card__link {
  display: block;
  margin-inline: calc(-1 * var(--space-sm));
  padding: var(--space-sm);
  border-radius: var(--radius);
  font-size: var(--fs-body);
  line-height: 1.5;
  color: var(--text);
  text-decoration: none;
  overflow-wrap: anywhere;
}

.sources-card__link:hover {
  background: var(--cell);
}

.sources-card__toggle {
  margin-top: var(--space-sm);
  background: var(--cell);
}

.sources-card .sources-card__toggle:hover {
  background: color-mix(in srgb, var(--cell), var(--text) 10%);
}
</style>
