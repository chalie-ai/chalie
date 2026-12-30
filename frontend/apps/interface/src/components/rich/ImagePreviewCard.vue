<script setup lang="ts">
import { computed, ref } from 'vue';
import { withAccessToken } from '@chalie/shared';
import { renderMarkup } from '../../composables/useMarkup';
import ImagePreviewModal from '../overlays/ImagePreviewModal.vue';

export interface ImagePreviewPayload {
  url: string;
  alt?: string;
  subtitle?: string;
}

const props = defineProps<{
  payload: ImagePreviewPayload;
  synthesis?: string;
}>();

const THUMB_CAP = 640;

const isOpen = ref(false);
const ratio = ref(0);

const src = computed(() => withAccessToken(props.payload.url));

const thumbStyle = computed(() =>
  ratio.value ? { width: `min(${THUMB_CAP}px, 90vw, ${THUMB_CAP * ratio.value}px)` } : undefined,
);

const synthesisHtml = computed<string>(() =>
  props.synthesis?.trim() ? renderMarkup(props.synthesis) : '',
);

function onLoad(e: Event): void {
  const img = e.target as HTMLImageElement;
  if (img.naturalWidth && img.naturalHeight) ratio.value = img.naturalWidth / img.naturalHeight;
}

function open(): void {
  isOpen.value = true;
}

function close(): void {
  isOpen.value = false;
}
</script>

<template>
  <div class="rich-card image-preview-card">
    <figure class="image-preview-card__figure" :style="thumbStyle">
      <button type="button" class="image-preview-card__open" aria-haspopup="dialog" @click="open">
        <img
          class="image-preview-card__img"
          :src="src"
          :alt="payload.alt || 'preview'"
          referrerpolicy="no-referrer"
          @load="onLoad"
        />
      </button>
      <figcaption v-if="payload.subtitle" class="image-preview-card__caption">
        {{ payload.subtitle }}
      </figcaption>
      <!-- eslint-disable-next-line vue/no-v-html -->
      <div v-if="synthesisHtml" class="image-preview-card__caption chalie-markup" v-html="synthesisHtml" />
    </figure>
    <ImagePreviewModal
      v-if="isOpen"
      :src="src"
      :alt="payload.alt || 'preview'"
      max-w="90vw"
      max-h="70vh"
      fill
      @close="close"
    />
  </div>
</template>

<style scoped lang="scss">
.image-preview-card {
  width: fit-content;
  max-width: 100%;
}

.image-preview-card__figure {
  margin: 0;
  max-width: 100%;
}

.image-preview-card__open {
  display: block;
  width: 100%;
  margin: 0;
  padding: 0;
  background: none;
}

.image-preview-card__img {
  width: 100%;
  max-width: 640px;
  height: auto;
  max-height: 640px;
  object-fit: contain;
  display: block;
}

.image-preview-card__caption {
  margin: 10px 0 0;
  color: var(--muted);
  font-size: var(--fs-body);
  line-height: 1.4;
  overflow-wrap: anywhere;
}
</style>