<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { onBeforeUnmount, onMounted } from 'vue';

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
  <div
    class="side-drawer__scrim"
    :class="{ hidden: !open }"
    aria-hidden="true"
    @click="emit('close')"
  ></div>

  <aside class="side-drawer" :class="{ hidden: !open }" :aria-label="title">
    <div class="side-drawer__header">
      <h2 class="side-drawer__title">{{ title }}</h2>
      <button
        class="btn-icon side-drawer__close"
        :aria-label="`Close ${title.toLowerCase()} panel`"
        @click="emit('close')"
      >
        <Icon name="x" :size="16" />
      </button>
    </div>

    <div class="side-drawer__list">
      <slot />
    </div>
  </aside>
</template>

<style scoped lang="scss">

.side-drawer__scrim {
  position: fixed;
  inset: 0;
  z-index: 199;

  &.hidden {
    display: none;
  }
}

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

.side-drawer__list {
  flex: 1;
  overflow-y: auto;
  padding: 8px 0;
}
</style>
