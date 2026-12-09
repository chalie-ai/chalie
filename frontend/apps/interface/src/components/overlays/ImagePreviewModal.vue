<script setup lang="ts">
import { Icon } from '@chalie/shared';
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';

interface Props {
  src: string;
  alt?: string;
  maxW?: string;
  maxH?: string;
  fill?: boolean;
}

const props = withDefaults(defineProps<Props>(), {
  alt: () => 'attached',
  maxW: () => '100%',
  maxH: () => '100%',
  fill: false,
});

const emit = defineEmits<{ close: [] }>();

const ratio = ref(0);

const fitStyle = computed(() =>
  props.fill && ratio.value
    ? { width: `min(${props.maxW}, calc(${props.maxH} * ${ratio.value}))` }
    : { maxWidth: props.maxW, maxHeight: props.maxH },
);

function onLoad(e: Event): void {
  const img = e.target as HTMLImageElement;
  if (img.naturalWidth && img.naturalHeight) ratio.value = img.naturalWidth / img.naturalHeight;
}

function onKey(e: KeyboardEvent): void {
  if (e.key !== 'Escape') return;
  e.stopPropagation();
  emit('close');
}
onMounted(() => window.addEventListener('keydown', onKey, true));
onBeforeUnmount(() => window.removeEventListener('keydown', onKey, true));
</script>

<template>
  <Teleport to="body">
    <div class="img-modal" role="dialog" aria-modal="true" @click.self="emit('close')">
      <button
        class="img-modal__close"
        type="button"
        aria-label="Close preview"
        @click="emit('close')"
      >
        <Icon name="x" :size="16" />
      </button>
      <img
        class="img-modal__img"
        :src="src"
        :alt="alt"
        :style="fitStyle"
        referrerpolicy="no-referrer"
        @load="onLoad"
      />
    </div>
  </Teleport>
</template>

<style scoped lang="scss">
.img-modal {
  position: fixed;
  inset: 0;
  z-index: 1200;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: var(--space-xl);
  background: var(--bg);
}

.img-modal__img {
  object-fit: contain;
}

.img-modal__close {
  position: absolute;
  top: var(--space-md);
  right: var(--space-md);
  display: flex;
  align-items: center;
  justify-content: center;
  width: var(--control-h);
  height: var(--control-h);
  background: var(--surface-2);
  color: var(--text);
  cursor: pointer;

  &:hover {
    background: var(--cell);
  }

  &:active {
    translate: 0 1px;
  }
}
</style>
