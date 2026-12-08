<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useArtifactsStore } from '../../stores/artifacts';
import { useSessionStore } from '../../stores/session';
import type { ArtifactVisibility } from '../../api/artifacts';
import { showToast } from '../../utils/toast';

const artifacts = useArtifactsStore();
const session = useSessionStore();

const panelRef = ref<HTMLElement | null>(null);
const shareWrapRef = ref<HTMLElement | null>(null);
const shareOpen = ref(false);

const name = computed(() => artifacts.previewName ?? '');
const src = computed(() => `/artifacts/${encodeURIComponent(name.value)}`);
const link = computed(() => `${window.location.origin}${src.value}`);
const visibility = computed<ArtifactVisibility>(
  () => artifacts.items.find((item) => item.name === name.value)?.visibility ?? 'private',
);

async function copyLink(): Promise<void> {
  if (!navigator.clipboard) {
    showToast("Couldn't copy that link");
    return;
  }
  await navigator.clipboard.writeText(link.value).then(
    () => showToast('Link copied'),
    () => showToast("Couldn't copy that link"),
  );
}

function openTab(): void {
  window.open(link.value, '_blank', 'noopener');
}

async function removeArtifact(): Promise<void> {
  const target = name.value;
  if (!target) return;
  await artifacts.remove(target);
  if (artifacts.previewName) return;
  session.closeThreadPanel();
}

function toggleShare(): void {
  shareOpen.value = !shareOpen.value;
}

async function chooseVisibility(next: ArtifactVisibility): Promise<void> {
  shareOpen.value = false;
  await artifacts.setVisibility(name.value, next);
}

function onDocumentClick(e: MouseEvent): void {
  const wrap = shareWrapRef.value;
  if (shareOpen.value && wrap && !e.composedPath().includes(wrap)) shareOpen.value = false;
}

function onKeydown(e: KeyboardEvent): void {
  if (e.key !== 'Escape') return;
  e.stopPropagation();
  if (shareOpen.value) {
    shareOpen.value = false;
    return;
  }
  artifacts.closePreview();
}

watch(
  () => artifacts.previewName,
  async (opened) => {
    shareOpen.value = false;
    if (opened) window.addEventListener('keydown', onKeydown, true);
    else window.removeEventListener('keydown', onKeydown, true);
    if (!opened) return;
    if (!artifacts.items.some((item) => item.name === opened)) void artifacts.load();
    await nextTick();
    panelRef.value?.focus();
  },
);

onMounted(() => {
  document.addEventListener('click', onDocumentClick);
  if (artifacts.previewName) window.addEventListener('keydown', onKeydown, true);
});
onBeforeUnmount(() => {
  document.removeEventListener('click', onDocumentClick);
  window.removeEventListener('keydown', onKeydown, true);
});
</script>

<template>
  <section
    v-if="artifacts.previewName"
    ref="panelRef"
    class="artifact-preview"
    role="dialog"
    aria-modal="true"
    :aria-label="`Artifact ${name}`"
    tabindex="-1"
  >
    <header class="artifact-preview__bar">
      <button
        type="button"
        class="btn-icon artifact-preview__back"
        aria-label="Close artifact preview"
        title="Close"
        @click="artifacts.closePreview()"
      >
        <Icon name="arrow-left" :size="16" />
      </button>
      <span class="artifact-preview__name" :title="name">{{ name }}</span>
      <div class="artifact-preview__actions">
        <button
          type="button"
          class="btn artifact-preview__action"
          aria-label="Copy link"
          @click="copyLink"
        >
          <Icon name="copy" :size="16" />
          <span class="artifact-preview__label">Copy link</span>
        </button>
        <button
          type="button"
          class="btn artifact-preview__action"
          aria-label="Open"
          @click="openTab"
        >
          <Icon name="external-link" :size="16" />
          <span class="artifact-preview__label">Open</span>
        </button>
        <button
          type="button"
          class="btn btn-danger artifact-preview__action"
          aria-label="Delete"
          @click="removeArtifact"
        >
          <Icon name="trash-2" :size="16" />
          <span class="artifact-preview__label">Delete</span>
        </button>
        <div ref="shareWrapRef" class="artifact-preview__share">
          <button
            type="button"
            class="btn artifact-preview__action"
            aria-label="Share"
            aria-haspopup="menu"
            :aria-expanded="shareOpen"
            @click.stop="toggleShare"
          >
            <Icon v-if="visibility === 'public'" name="globe" :size="16" />
            <Icon v-else name="lock" :size="16" />
            <span class="artifact-preview__label">Share</span>
          </button>
          <div
            v-if="shareOpen"
            class="artifact-preview__menu"
            role="menu"
            aria-label="Artifact visibility"
          >
            <button
              type="button"
              role="menuitemradio"
              class="artifact-preview__menu-item"
              :class="{ 'artifact-preview__menu-item--current': visibility === 'private' }"
              :aria-checked="visibility === 'private'"
              @click="chooseVisibility('private')"
            >
              <Icon name="lock" :size="16" />
              <span class="artifact-preview__menu-label">Private</span>
              <Icon v-if="visibility === 'private'" name="check" :size="16" />
            </button>
            <button
              type="button"
              role="menuitemradio"
              class="artifact-preview__menu-item"
              :class="{ 'artifact-preview__menu-item--current': visibility === 'public' }"
              :aria-checked="visibility === 'public'"
              @click="chooseVisibility('public')"
            >
              <Icon name="globe" :size="16" />
              <span class="artifact-preview__menu-label">Public</span>
              <Icon v-if="visibility === 'public'" name="check" :size="16" />
            </button>
          </div>
        </div>
      </div>
    </header>

    <iframe
      :key="name"
      class="artifact-preview__frame"
      :src="src"
      sandbox="allow-scripts"
      :title="name"
    />
  </section>
</template>

<style scoped lang="scss">
.artifact-preview {
  position: fixed;
  inset: 56px 0 0;
  z-index: 150;
  display: flex;
  flex-direction: column;
  background: var(--surface);
  overflow: hidden;
  outline: none;
}

.artifact-preview__bar {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  gap: var(--space-sm);
  height: 46px;
  padding: 0 var(--space-lg);
}

.artifact-preview__back {
  margin-left: calc(-1 * var(--space-sm));
}

.artifact-preview__name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
  font: 600 var(--fs-body) var(--font-ui);
  color: var(--text);
}

.artifact-preview__actions {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  gap: var(--space-sm);
}

.artifact-preview__action {
  height: var(--control-h);
  padding: 0 var(--space-sm);
}

@media (max-width: 640px) {
  .artifact-preview__bar {
    padding: 0 var(--space-md);
  }

  .artifact-preview__action {
    width: var(--control-h);
    padding: 0;
  }

  .artifact-preview__label {
    display: none;
  }
}

.artifact-preview__share {
  position: relative;
}

.artifact-preview__menu {
  position: absolute;
  top: 100%;
  right: 0;
  z-index: 200;
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin-top: 6px;
  padding: var(--space-xs);
  min-width: 180px;
  background: var(--surface-2);
  border-radius: var(--radius);
}

.artifact-preview__menu-item {
  display: flex;
  align-items: center;
  gap: var(--space-sm);
  width: 100%;
  min-height: var(--control-h);
  padding: 0 var(--space-sm);
  border-radius: var(--radius);
  background: transparent;
  color: var(--text);
  font: 400 var(--fs-body) var(--font-ui);
  text-align: left;
  cursor: pointer;
}

.artifact-preview__menu-item:hover {
  background: var(--cell);
}

.artifact-preview__menu-item--current {
  background: var(--cell);
  font-weight: 600;
}

.artifact-preview__menu-label {
  flex: 1;
  min-width: 0;
}

.artifact-preview__frame {
  flex: 1;
  min-height: 0;
  width: 100%;
  border: 0;
  background: var(--surface);
}
</style>
