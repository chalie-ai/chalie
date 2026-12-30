<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue';
import { useArtifactsStore } from '../../stores/artifacts';
import ArtifactCard from './ArtifactCard.vue';

const artifacts = useArtifactsStore();
const query = ref('');
const panelRef = ref<HTMLElement | null>(null);
const bodyRef = ref<HTMLElement | null>(null);
const scrimRef = ref<HTMLElement | null>(null);

const rows = computed(() => {
  const needle = query.value.trim().toLowerCase();
  if (!needle) return artifacts.items;
  return artifacts.items.filter((item) => item.name.toLowerCase().includes(needle));
});

let opener: HTMLElement | null = null;

function close(): void {
  artifacts.closeGallery();
}

function onKeydown(e: KeyboardEvent): void {
  if (e.key !== 'Escape' || !artifacts.galleryOpen) return;
  e.preventDefault();
  e.stopPropagation();
  close();
}

function onClick(e: MouseEvent): void {
  if (e.target === scrimRef.value) close();
}

watch(
  () => artifacts.galleryOpen,
  async (open) => {
    if (!open) {
      window.removeEventListener('keydown', onKeydown, true);
      window.removeEventListener('click', onClick, true);
      query.value = '';
      if (!artifacts.previewName && opener?.isConnected) opener.focus();
      opener = null;
      return;
    }
    opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    void artifacts.load();
    window.addEventListener('keydown', onKeydown, true);
    window.addEventListener('click', onClick, true);
    await nextTick();
    panelRef.value?.focus();
  },
);

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeydown, true);
  window.removeEventListener('click', onClick, true);
});
</script>

<template>
  <template v-if="artifacts.galleryOpen">
    <div ref="scrimRef" class="artifacts-gallery__scrim" aria-hidden="true"></div>

    <section
      ref="panelRef"
      class="artifacts-gallery"
      role="dialog"
      aria-modal="true"
      aria-label="Artifacts"
      tabindex="-1"
    >
      <header class="artifacts-gallery__header">
        <h2 class="artifacts-gallery__title">Artifacts</h2>
        <div class="artifacts-gallery__field">
          <Icon name="search" :size="16" />
          <input
            v-model="query"
            class="artifacts-gallery__input"
            autocomplete="off"
            spellcheck="false"
            placeholder="Search by name"
            aria-label="Search artifacts by name"
          />
        </div>
        <button
          type="button"
          class="artifacts-gallery__close"
          aria-label="Close artifacts"
          title="Close"
          @click="close()"
        >
          <Icon name="x" :size="16" />
        </button>
      </header>

      <div ref="bodyRef" class="artifacts-gallery__body">
        <p v-if="!artifacts.items.length" class="drawer-empty">No artifacts yet</p>
        <p v-else-if="!rows.length" class="drawer-empty">No artifact matches your search</p>
        <div v-else class="artifacts-gallery__grid">
          <ArtifactCard v-for="item in rows" :key="item.name" :item="item" :root="bodyRef" />
        </div>
      </div>
    </section>
  </template>
</template>

<style scoped lang="scss">
.artifacts-gallery__scrim {
  position: fixed;
  inset: 0;
  z-index: 199;
  background: color-mix(in srgb, var(--bg) 55%, transparent);
  backdrop-filter: blur(12px);
  -webkit-backdrop-filter: blur(12px);
}

[data-theme="light"] .artifacts-gallery__scrim {
  background: var(--backdrop);
}

.artifacts-gallery {
  position: fixed;
  inset: 0;
  z-index: 200;
  margin: auto;
  display: flex;
  flex-direction: column;
  width: min(1200px, 100% - 80px);
  height: calc(100% - 80px);
  background: var(--surface);
  border-radius: var(--radius-card);
  box-shadow: var(--shadow-menu);
  overflow: hidden;
  outline: none;
}

.artifacts-gallery__header {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 12px;
  padding: 24px 24px 0;
}

.artifacts-gallery__title {
  flex: 1;
  margin: 0;
  font-size: var(--fs-title);
  font-weight: 600;
  line-height: 32px;
  color: var(--text);
}

.artifacts-gallery__field {
  display: flex;
  align-items: center;
  gap: var(--space-sm);
  width: 240px;
  height: var(--control-h);
  padding: 0 var(--space-sm);
  background: var(--surface-2);
  color: var(--muted);
  border-radius: var(--radius);
}

[data-theme="light"] .artifacts-gallery__field {
  border: 1px solid var(--line);
  background: var(--surface);
}

[data-theme="light"] .artifacts-gallery__field:hover,
[data-theme="light"] .artifacts-gallery__field:focus-within {
  border-color: var(--control);
}

.artifacts-gallery__input {
  flex: 1;
  min-width: 0;
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--text);
  font: 400 var(--fs-body) var(--font-ui);
}

.artifacts-gallery__input::placeholder {
  color: var(--muted);
}

.artifacts-gallery__close {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 32px;
  height: 32px;
  padding: 0;
  border: 0;
  border-radius: var(--radius);
  background: transparent;
  color: var(--muted);
  cursor: pointer;

  &:hover {
    background: var(--cell);
    color: var(--text);
  }
}

.artifacts-gallery__body {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 24px;
  margin-top: 8px;
}

.artifacts-gallery__grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 16px;
}

@media (max-width: 1199px) {
  .artifacts-gallery__grid {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
}

@media (max-width: 767px) {
  .artifacts-gallery__grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}

@media (max-width: 640px) {
  .artifacts-gallery {
    inset: 0;
    width: auto;
    height: auto;
    border-radius: 0;
    padding: env(safe-area-inset-top) env(safe-area-inset-right)
      env(safe-area-inset-bottom) env(safe-area-inset-left);
  }

  .artifacts-gallery__header {
    padding: 16px 16px 0;
  }

  .artifacts-gallery__field {
    order: 1;
    flex: 1 0 100%;
    width: 100%;
  }

  .artifacts-gallery__body {
    padding: 12px;
  }

  .artifacts-gallery__grid {
    gap: 12px;
  }
}
</style>
