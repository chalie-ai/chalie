<script setup lang="ts">
import { Icon, withAccessToken } from '@chalie/shared';
import { onBeforeUnmount, ref, watch } from 'vue';
import type { Artifact } from '../../api/artifacts';
import { useArtifactsStore } from '../../stores/artifacts';

const props = defineProps<{
  item: Artifact;
  root: HTMLElement | null;
}>();

const artifacts = useArtifactsStore();
const cardRef = ref<HTMLElement | null>(null);
const frameSrc = ref('');
let observer: IntersectionObserver | null = null;

function loadFrame(): void {
  if (frameSrc.value) return;
  frameSrc.value = withAccessToken(`/artifacts/${encodeURIComponent(props.item.name)}`);
  observer?.disconnect();
  observer = null;
}

watch(
  [cardRef, () => props.root],
  ([, root]) => {
    if (observer || !root || !cardRef.value) return;
    observer = new IntersectionObserver(
      (entries) => {
        if (!entries.some((entry) => entry.isIntersecting)) return;
        loadFrame();
      },
      { root, rootMargin: '200px' },
    );
    observer.observe(cardRef.value);
  },
  { immediate: true },
);

onBeforeUnmount(() => {
  observer?.disconnect();
  observer = null;
});
</script>

<template>
  <article ref="cardRef" class="artifact-card">
    <div class="artifact-card__preview" aria-hidden="true">
      <iframe
        v-if="frameSrc"
        class="artifact-card__frame"
        :src="frameSrc"
        :title="item.name"
        sandbox="allow-scripts allow-popups allow-popups-to-escape-sandbox"
        tabindex="-1"
      />
    </div>

    <div class="artifact-card__body">
      <button
        type="button"
        class="artifact-card__title"
        :title="item.name"
        @click="artifacts.openPreview(item.name)"
      >
        {{ item.name }}
      </button>

      <div class="artifact-card__footer">
        <span class="artifact-card__date" :title="item.modified">{{ item.modified_short }}</span>
        <div class="artifact-card__actions">
          <button
            type="button"
            class="artifact-card__action"
            aria-label="Copy link"
            title="Copy link"
            @click="artifacts.copyLink(item.name)"
          >
            <Icon name="copy" :size="16" />
          </button>
          <button
            type="button"
            class="artifact-card__action"
            aria-label="Open"
            title="Open"
            @click="artifacts.openInTab(item.name)"
          >
            <Icon name="external-link" :size="16" />
          </button>
          <button
            type="button"
            class="artifact-card__action artifact-card__action--delete"
            aria-label="Delete"
            title="Delete"
            @click="artifacts.remove(item.name)"
          >
            <Icon name="trash-2" :size="16" />
          </button>
        </div>
      </div>
    </div>
  </article>
</template>

<style scoped lang="scss">
.artifact-card {
  position: relative;
  display: flex;
  flex-direction: column;
  min-width: 0;
  overflow: hidden;
  border-radius: 8px;
  background: var(--surface-2);

  &:hover {
    background: var(--cell);
  }
}

.artifact-card__preview {
  position: relative;
  display: block;
  width: 100%;
  aspect-ratio: 1.618 / 1;
  padding: 0;
  border: 0;
  overflow: hidden;
  background: var(--cell);
  cursor: pointer;
}

.artifact-card__frame {
  display: block;
  width: 400%;
  height: 400%;
  border: 0;
  background: var(--surface);
  transform: scale(0.25);
  transform-origin: top left;
  pointer-events: none;
}

.artifact-card__body {
  padding: 10px 12px;
}

.artifact-card__title {
  display: block;
  width: 100%;
  padding: 0;
  border: 0;
  background: none;
  color: var(--text);
  font: 600 var(--fs-body) var(--font-ui);
  line-height: 1.4;
  text-align: left;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  cursor: pointer;

  &::after {
    content: '';
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    aspect-ratio: 1.618 / 1;
    z-index: 1;
    cursor: pointer;
  }
}

.artifact-card__footer {
  display: flex;
  flex-wrap: nowrap;
  align-items: center;
  gap: 4px;
  margin-top: 4px;
}

.artifact-card__date {
  flex: 1 1 auto;
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
  font-size: var(--fs-mono);
  color: var(--muted);
}

.artifact-card__actions {
  display: flex;
  flex: none;
  gap: 0;
  margin-left: auto;
}

.artifact-card__action {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 32px;
  height: 32px;
  padding: 0;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--muted);
  cursor: pointer;

  &:hover {
    background: var(--cell);
    color: var(--text);
  }
}

.artifact-card:hover .artifact-card__action:hover {
  background: var(--surface);
}

.artifact-card__action--delete:hover {
  color: var(--deny-text);
}

@media (max-width: 640px) {
  .artifact-card__body {
    padding: 10px 8px;
  }
}
</style>
