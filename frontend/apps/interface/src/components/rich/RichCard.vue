<script setup lang="ts">
import { ref, watch, type Component } from 'vue';
import { LoadingSkeleton } from '@chalie/shared';
import { renderMarkup } from '../../composables/useMarkup';
import { lastDetail, rereadDetail } from '../../utils/toolCallDetails';

const props = defineProps<{
  component: Component;
  toolCallId: number;
  synthesis?: string | null;
  createdAt?: string | null;
}>();

const payload = ref<Record<string, unknown> | null>(lastDetail(props.toolCallId)?.card ?? null);
const failed = ref(false);

watch(
  () => props.toolCallId,
  async (id) => {
    payload.value = lastDetail(id)?.card ?? null;
    failed.value = false;
    try {
      const detail = await rereadDetail({ id, state: 'done' });
      if (id !== props.toolCallId) return;
      payload.value = detail.card ?? null;
      failed.value = detail.card == null;
    } catch {
      if (id === props.toolCallId) failed.value = true;
    }
  },
  { immediate: true },
);
</script>

<template>
  <component
    :is="component"
    v-if="payload"
    :payload="payload"
    :synthesis="synthesis"
    :created-at="createdAt"
  />
  <div v-else-if="failed" class="speech-form__text chalie-markup" v-html="renderMarkup(synthesis ?? '')" />
  <LoadingSkeleton v-else :rows="2" label="Loading card" />
</template>
