<script setup lang="ts">
import { ref, watch } from 'vue';
import { withAccessToken } from '@chalie/shared';
import { useArtifactsStore } from '../../stores/artifacts';

export interface ArtifactSharePayload {
  name: string;
  url: string;
  visibility: 'private' | 'public';
}

const props = defineProps<{
  payload: ArtifactSharePayload;
  synthesis?: string;
}>();

const artifacts = useArtifactsStore();

const frameSrc = ref(withAccessToken(props.payload.url));

watch(
  () => props.payload.url,
  (url) => {
    frameSrc.value = withAccessToken(url);
  },
);

function open(): void {
  artifacts.openPreview(props.payload.name);
}
</script>

<template>
  <div class="rich-card artifact-share-card">
    <button type="button" class="artifact-share-card__open" @click="open">
      <span class="artifact-share-card__clip">
        <iframe
          class="artifact-share-card__frame"
          :src="frameSrc"
          :title="payload.name"
          sandbox="allow-scripts allow-popups allow-popups-to-escape-sandbox"
          loading="lazy"
          tabindex="-1"
        />
      </span>
      <span class="artifact-share-card__name">{{ payload.name }}</span>
    </button>
  </div>
</template>

<style scoped lang="scss">
.rich-card.artifact-share-card {
  padding: 0;
  width: 320px;
  max-width: 100%;
  overflow: hidden;
  border-radius: var(--radius-card);
}

.artifact-share-card__open {
  display: block;
  width: 100%;
  padding: 0;
  background: none;
  text-align: left;
}

.artifact-share-card__open:hover .artifact-share-card__name {
  color: var(--text);
}

.artifact-share-card__clip {
  display: block;
  position: relative;
  width: 320px;
  max-width: 100%;
  height: 180px;
  overflow: hidden;
  background: var(--cell);
}

.artifact-share-card__frame {
  display: block;
  width: 1280px;
  height: 720px;
  border: 0;
  transform: scale(0.25);
  transform-origin: top left;
  pointer-events: none;
  background: var(--surface);
}

.artifact-share-card__name {
  display: block;
  margin: 10px 0 0;
  padding: 0 16px 12px;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
  color: var(--muted);
  font-size: var(--fs-body);
  line-height: 1.4;
}
</style>
