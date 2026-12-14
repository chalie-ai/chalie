<script setup lang="ts">
import type { QuoteBlock } from '../../utils/quoteBlocks';

defineProps<{ blocks: readonly QuoteBlock[] }>();
</script>

<template>
  <ul class="quote-blocks">
    <li v-for="(block, i) in blocks" :key="i" class="quote-blocks__item">
      <span class="quote-blocks__quote">{{ block.quote }}</span>
      <span v-if="block.reply" class="quote-blocks__reply">{{ block.reply }}</span>
    </li>
  </ul>
</template>

<style scoped lang="scss">
.quote-blocks {
  display: flex;
  flex-direction: column;
  gap: 10px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.quote-blocks__item {
  display: flex;
  flex-direction: column;
  gap: 6px;
  white-space: pre-wrap;
  overflow-wrap: break-word;
  line-height: 1.55;
}

.quote-blocks__quote {
  padding-left: 10px;
  border-left: 2px solid color-mix(in srgb, var(--muted) 40%, transparent);
  font-weight: 400;
  opacity: 0.8;
}

.quote-blocks__reply {
  font-weight: 400;
}
</style>
