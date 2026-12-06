<script setup lang="ts">
/**
 * Side drawer shell — the scrim, right-anchored panel, header (title + close),
 * and scrollable list region shared by every right-side overlay (the Activity
 * drawer, the Scheduler dock).
 * Consumers pass a title and their list rows via the default slot; this
 * component owns showing and hiding and Escape-to-close, so the rows are all a
 * consumer has to think about.
 *
 * Controlled: `open` shows or hides the panel at once; a close request (scrim,
 * close button, or Escape) is reported via `close` — the parent flips its own
 * state, which flows back down through `open`.
 */
import { onBeforeUnmount, onMounted } from 'vue';
import { X } from '@lucide/vue';

const props = defineProps<{
  open: boolean;
  title: string;
}>();

const emit = defineEmits<{
  (e: 'close'): void;
}>();

function handleKeydown(e: KeyboardEvent): void {
  if (e.key === 'Escape' && props.open) emit('close');
}

onMounted(() => {
  document.addEventListener('keydown', handleKeydown);
});

onBeforeUnmount(() => {
  document.removeEventListener('keydown', handleKeydown);
});
</script>

<template>
  <!-- Scrim -->
  <div
    class="side-drawer__scrim"
    :class="{ hidden: !open }"
    aria-hidden="true"
    @click="emit('close')"
  ></div>

  <!-- Panel -->
  <aside class="side-drawer" :class="{ hidden: !open }" :aria-label="title">
    <div class="side-drawer__header">
      <h2 class="side-drawer__title">{{ title }}</h2>
      <button
        class="btn-icon side-drawer__close"
        :aria-label="`Close ${title.toLowerCase()} panel`"
        @click="emit('close')"
      >
        <X :size="16" aria-hidden="true" />
      </button>
    </div>

    <div class="side-drawer__list">
      <slot />
    </div>
  </aside>
</template>

<style scoped lang="scss">
// ── Scrim ──────────────────────────────────────────────────────────────────────
// A transparent click-catcher: a click anywhere outside the panel closes it.

.side-drawer__scrim {
  position: fixed;
  inset: 0;
  z-index: 199;

  &.hidden {
    display: none;
  }
}

// ── Drawer panel ───────────────────────────────────────────────────────────────

.side-drawer {
  position: fixed;
  top: 0;
  right: 0;
  height: 100%;
  width: 320px;
  max-width: 90vw;
  background: var(--surface);
  z-index: 200;
  display: flex;
  flex-direction: column;
  overflow: hidden;

  &.hidden {
    display: none;
  }
}

.side-drawer__header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 16px 16px 12px;
  flex-shrink: 0;
}

.side-drawer__title {
  margin: 0;
  font-size: var(--fs-title);
  font-weight: 600;
  color: var(--text);
}

.side-drawer__close {
  color: var(--muted);

  &:hover {
    color: var(--text);
  }
}

// ── List ───────────────────────────────────────────────────────────────────────

.side-drawer__list {
  flex: 1;
  overflow-y: auto;
  padding: 8px 0;
}
</style>
