<script setup lang="ts">
import { computed } from 'vue';
import type { ConversationSegment } from '../../api/conversation';
import { renderMarkup } from '../../composables/useMarkup';
import RichCard from '../rich/RichCard.vue';
import type { RichCardEntry } from '../rich/richRegistry';
import { resolveRichCard } from '../rich/richRegistry';

const props = defineProps<{ segments: ConversationSegment[] }>();

const resolved = computed<{ seg: ConversationSegment; richEntry: RichCardEntry | null }[]>(() =>
  props.segments.map((seg) => ({
    seg,
    richEntry: seg.type === 'rich' ? (resolveRichCard(seg.tag ?? '') ?? null) : null,
  })),
);
</script>

<template>
  <template v-for="(item, idx) in resolved" :key="idx">
    <div
      v-if="item.seg.type === 'text'"
      class="speech-form__text chalie-markup"
      v-html="renderMarkup(item.seg.content ?? '')"
    />

    <template v-else-if="item.seg.type === 'rich'">
      <template v-if="item.richEntry && item.seg.tool_call_id != null">
        <RichCard
          :component="item.richEntry.component"
          :tool-call-id="item.seg.tool_call_id"
          :synthesis="item.seg.synthesis"
          :created-at="item.seg.created_at"
        />
      </template>
      <div
        v-else
        class="speech-form__text chalie-markup"
        v-html="renderMarkup(item.seg.synthesis ?? item.seg.content ?? '')"
      />
    </template>
  </template>
</template>
